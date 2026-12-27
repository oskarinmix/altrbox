//! Reescritura del HTML con el analizador y limpieza final con ammonia.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use ammonia::UrlRelative;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, EndTag, StartTag, Tag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
};

use crate::css::sanitize_style_attribute;
use crate::text::{escape_attr, escape_text};

const MAX_CID_BYTES: usize = 10 * 1024 * 1024;
const MAX_DEPTH: usize = 256;

const DROP_WITH_CONTENT: &[&str] = &[
    "script", "style", "iframe", "object", "noscript", "template", "svg", "math", "title",
    "textarea", "xmp", "noembed", "noframes",
];

const DROP_TAGS: &[&str] = &[
    "embed", "form", "input", "button", "meta", "base", "link", "frame", "frameset", "applet",
    "select", "option", "optgroup", "datalist", "keygen", "output", "dialog",
];

// Suelen quedar sin cerrar y no se anidan sin otra etiqueta que sí cuenta.
const OPTIONAL_END_TAGS: &[&str] =
    &["p", "li", "dt", "dd", "tr", "td", "th", "thead", "tbody", "tfoot", "colgroup"];

const VOID_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

#[derive(Clone)]
pub struct InlineImage {
    pub mime: String,
    pub bytes: Vec<u8>,
}

pub struct RewriteResult {
    pub html: String,
    pub remote_images: Vec<String>,
}

struct RewriteSink {
    output: RefCell<String>,
    remote_images: RefCell<Vec<String>>,
    seen_remote: RefCell<HashSet<String>>,
    cid_images: HashMap<String, InlineImage>,
    cid_budget: Cell<usize>,
    drop_until: RefCell<Option<String>>,
    depth: Cell<usize>,
    skip_depth: Cell<usize>,
}

impl RewriteSink {
    fn new(cid_images: HashMap<String, InlineImage>) -> Self {
        Self {
            output: RefCell::new(String::new()),
            remote_images: RefCell::new(Vec::new()),
            seen_remote: RefCell::new(HashSet::new()),
            cid_images,
            cid_budget: Cell::new(MAX_CID_BYTES),
            drop_until: RefCell::new(None),
            depth: Cell::new(0),
            skip_depth: Cell::new(0),
        }
    }

    fn dropping(&self) -> bool {
        self.drop_until.borrow().is_some()
    }

    fn write_start(&self, tag: &Tag) {
        let name = tag.name.as_ref() as &str;
        if DROP_TAGS.contains(&name) || DROP_WITH_CONTENT.contains(&name) {
            return;
        }
        let nests = !VOID_TAGS.contains(&name) && !OPTIONAL_END_TAGS.contains(&name);
        if nests && self.depth.get() >= MAX_DEPTH {
            self.skip_depth.set(self.skip_depth.get() + 1);
            return;
        }
        let mut out = self.output.borrow_mut();
        out.push('<');
        out.push_str(name);
        for attr in rewrite_attrs(name, &tag.attrs, self) {
            out.push(' ');
            out.push_str(&attr.0);
            out.push_str("=\"");
            escape_attr(&attr.1, &mut out);
            out.push('"');
        }
        out.push('>');
        if nests {
            self.depth.set(self.depth.get() + 1);
        }
    }

    fn write_end(&self, name: &str) {
        if DROP_TAGS.contains(&name) || DROP_WITH_CONTENT.contains(&name) {
            return;
        }
        if VOID_TAGS.contains(&name) {
            return;
        }
        if !OPTIONAL_END_TAGS.contains(&name) {
            if self.skip_depth.get() > 0 {
                self.skip_depth.set(self.skip_depth.get() - 1);
                return;
            }
            self.depth.set(self.depth.get().saturating_sub(1));
        }
        let mut out = self.output.borrow_mut();
        out.push_str("</");
        out.push_str(name);
        out.push('>');
    }
}

impl TokenSink for RewriteSink {
    type Handle = ();

    fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<()> {
        match token {
            TagToken(tag) if tag.kind == StartTag => {
                let name = (tag.name.as_ref() as &str).to_ascii_lowercase();
                if let Some(kind) = raw_kind(&name) {
                    *self.drop_until.borrow_mut() = Some(name);
                    return TokenSinkResult::RawData(kind);
                }
                if tag.self_closing && matches!(name.as_str(), "svg" | "math") {
                    return TokenSinkResult::Continue;
                }
                if DROP_WITH_CONTENT.contains(&name.as_str()) {
                    *self.drop_until.borrow_mut() = Some(name);
                    return TokenSinkResult::Continue;
                }
                if !self.dropping() {
                    self.write_start(&tag);
                }
                TokenSinkResult::Continue
            }
            TagToken(tag) if tag.kind == EndTag => {
                let name = (tag.name.as_ref() as &str).to_ascii_lowercase();
                if self.drop_until.borrow().as_ref().is_some_and(|open| open == &name) {
                    *self.drop_until.borrow_mut() = None;
                    return TokenSinkResult::Continue;
                }
                if !self.dropping() {
                    self.write_end(&name);
                }
                TokenSinkResult::Continue
            }
            Token::CharacterTokens(text) => {
                if !self.dropping() {
                    escape_text(&text, &mut self.output.borrow_mut());
                }
                TokenSinkResult::Continue
            }
            Token::NullCharacterToken => TokenSinkResult::Continue,
            _ => TokenSinkResult::Continue,
        }
    }
}

fn raw_kind(name: &str) -> Option<RawKind> {
    match name {
        "script" => Some(RawKind::ScriptData),
        "style" | "iframe" | "noembed" | "noframes" | "xmp" => Some(RawKind::Rawtext),
        "textarea" | "title" => Some(RawKind::Rcdata),
        _ => None,
    }
}

fn rewrite_attrs(
    tag: &str,
    attrs: &[html5ever::Attribute],
    sink: &RewriteSink,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut src = None;
    for attr in attrs {
        let name = attr.name.local.as_ref() as &str;
        let name = name.to_ascii_lowercase();
        if name.starts_with("on")
            || matches!(
                name.as_str(),
                "srcset" | "poster" | "background" | "xmlns" | "formaction" | "action" | "ping"
            )
        {
            continue;
        }
        if name == "src" {
            src = Some(attr.value.to_string());
            continue;
        }
        if name == "style" {
            if let Some(style) = sanitize_style_attribute(&attr.value) {
                out.push((name, style));
            }
            continue;
        }
        if name == "href" {
            if let Some(href) = allowed_href(&attr.value) {
                out.push((name, href));
            }
            continue;
        }
        if name == "data-remote-src" {
            continue;
        }
        out.push((name, attr.value.to_string()));
    }

    if tag == "img" {
        if let Some(src) = src {
            apply_img_src(&src, sink, &mut out);
        }
    } else if let Some(src) = src {
        // Otras etiquetas no conservan src: evitaría peticiones.
        let _ = src;
    }
    out
}

fn apply_img_src(src: &str, sink: &RewriteSink, out: &mut Vec<(String, String)>) {
    let trimmed = src.trim();
    if let Some(cid) = cid_key(trimmed) {
        if let Some(image) = lookup_cid(&sink.cid_images, &cid)
            && is_safe_image_mime(&image.mime)
            && image.bytes.len() <= sink.cid_budget.get()
        {
            sink.cid_budget.set(sink.cid_budget.get() - image.bytes.len());
            out.push(("src".into(), data_uri(&image.mime, &image.bytes)));
        }
        return;
    }
    if is_safe_data_image(trimmed) {
        out.push(("src".into(), trimmed.to_string()));
        return;
    }
    if let Some(url) = remote_http_url(trimmed) {
        let mut seen = sink.seen_remote.borrow_mut();
        if seen.insert(url.clone()) {
            sink.remote_images.borrow_mut().push(url.clone());
        }
        out.push(("data-remote-src".into(), url));
    }
}

fn lookup_cid<'a>(images: &'a HashMap<String, InlineImage>, cid: &str) -> Option<&'a InlineImage> {
    images.get(cid).or_else(|| {
        images.iter().find(|(key, _)| key.eq_ignore_ascii_case(cid)).map(|(_, image)| image)
    })
}

pub fn cid_key(src: &str) -> Option<String> {
    let trimmed = src.trim();
    let rest = trimmed
        .get(..4)
        .filter(|prefix| prefix.eq_ignore_ascii_case("cid:"))
        .map(|_| &trimmed[4..])?;
    let decoded = percent_decode(rest);
    let cleaned = decoded.trim().trim_matches(|c| c == '<' || c == '>');
    if cleaned.is_empty() { None } else { Some(cleaned.to_string()) }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn remote_http_url(src: &str) -> Option<String> {
    let trimmed = src.trim();
    let parsed = url::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" => Some(trimmed.to_string()),
        _ => None,
    }
}

fn allowed_href(href: &str) -> Option<String> {
    let trimmed = href.trim();
    let parsed = url::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" | "mailto" => Some(trimmed.to_string()),
        _ => None,
    }
}

pub fn is_safe_image_mime(mime: &str) -> bool {
    let mime = mime.split(';').next().unwrap_or(mime).trim().to_ascii_lowercase();
    mime.starts_with("image/") && mime != "image/svg+xml" && !mime.starts_with("image/svg")
}

pub fn is_safe_data_image(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("data:") else {
        return false;
    };
    let mime = rest.split([';', ',']).next().unwrap_or("");
    is_safe_image_mime(mime)
}

pub fn data_uri(mime: &str, bytes: &[u8]) -> String {
    let mime = mime.split(';').next().unwrap_or("application/octet-stream").trim();
    format!("data:{mime};base64,{}", STANDARD.encode(bytes))
}

pub fn rewrite_html(html: &str, cid_images: HashMap<String, InlineImage>) -> RewriteResult {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(html));
    let tokenizer = Tokenizer::new(RewriteSink::new(cid_images), Default::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    let sink = tokenizer.sink;
    RewriteResult { html: sink.output.into_inner(), remote_images: sink.remote_images.into_inner() }
}

pub fn sanitize_html(html: &str) -> String {
    let mut builder = ammonia::Builder::default();
    builder.add_tags(["font", "tfoot"]);
    builder.add_generic_attributes(["style", "align", "valign", "bgcolor", "width", "height"]);
    builder.add_tag_attributes(
        "table",
        ["bgcolor", "width", "height", "border", "cellpadding", "cellspacing", "align"],
    );
    builder.add_tag_attributes("td", ["bgcolor", "width", "height", "align", "valign"]);
    builder.add_tag_attributes("th", ["bgcolor", "width", "height", "align", "valign"]);
    builder.add_tag_attributes("tr", ["bgcolor", "align", "valign"]);
    builder.add_tag_attributes("font", ["color", "face", "size"]);
    builder
        .add_tag_attributes("img", ["data-remote-src", "src", "alt", "width", "height", "align"]);
    builder.url_schemes(HashSet::from(["http", "https", "mailto", "data"]));
    builder.url_relative(UrlRelative::Deny);
    builder.attribute_filter(|element, attribute, value| {
        if attribute.starts_with("on") {
            return None;
        }
        if attribute == "style" {
            return sanitize_style_attribute(value).map(Into::into);
        }
        if element == "img" && attribute == "src" {
            return is_safe_data_image(value).then(|| value.into());
        }
        if element == "img" && attribute == "data-remote-src" {
            return remote_http_url(value).map(Into::into);
        }
        if attribute == "href" {
            return allowed_href(value).map(Into::into);
        }
        if matches!(attribute, "srcset" | "poster" | "background") {
            return None;
        }
        Some(value.into())
    });
    builder.clean(html).to_string()
}

struct ImageSink {
    output: RefCell<String>,
    images: HashMap<String, (String, Vec<u8>)>,
}

impl TokenSink for ImageSink {
    type Handle = ();

    fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<()> {
        match token {
            TagToken(tag) if tag.kind == StartTag => {
                self.write_tag(&tag, true);
            }
            TagToken(tag) if tag.kind == EndTag => {
                let name = tag.name.as_ref() as &str;
                if !VOID_TAGS.contains(&name) {
                    let mut out = self.output.borrow_mut();
                    out.push_str("</");
                    out.push_str(name);
                    out.push('>');
                }
            }
            Token::CharacterTokens(text) => {
                escape_text(&text, &mut self.output.borrow_mut());
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl ImageSink {
    fn write_tag(&self, tag: &Tag, _start: bool) {
        let name = tag.name.as_ref() as &str;
        let mut out = self.output.borrow_mut();
        out.push('<');
        out.push_str(name);
        let remote = tag
            .attrs
            .iter()
            .find(|attr| attr.name.local.as_ref() as &str == "data-remote-src")
            .map(|attr| attr.value.to_string());
        let replacement = remote.as_ref().and_then(|url| self.images.get(url));
        for attr in &tag.attrs {
            let attr_name = attr.name.local.as_ref() as &str;
            if attr_name == "src" && replacement.is_some() {
                continue;
            }
            out.push(' ');
            out.push_str(attr_name);
            out.push_str("=\"");
            escape_attr(&attr.value, &mut out);
            out.push('"');
        }
        if let Some((mime, bytes)) = replacement {
            out.push_str(" src=\"");
            escape_attr(&data_uri(mime, bytes), &mut out);
            out.push('"');
        }
        out.push('>');
    }
}

pub fn apply_fetched_images(html: &str, images: &[(String, String, Vec<u8>)]) -> String {
    let mut map = HashMap::new();
    for (url, mime, bytes) in images {
        if is_safe_image_mime(mime) {
            map.insert(url.clone(), (mime.clone(), bytes.clone()));
        }
    }
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(html));
    let tokenizer = Tokenizer::new(
        ImageSink { output: RefCell::new(String::new()), images: map },
        Default::default(),
    );
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.output.into_inner()
}
