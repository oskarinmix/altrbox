//! Plain text turned into escaped HTML, with paragraphs and links.

/// Escapes the text, splits paragraphs and detects `http`/`https` links.
pub fn plain_text_to_html(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut html = String::new();
    for paragraph in split_paragraphs(&normalized) {
        html.push_str("<p>");
        let mut first = true;
        for line in paragraph.split('\n') {
            if !first {
                html.push_str("<br>");
            }
            first = false;
            html.push_str(&linkify_and_escape(line));
        }
        html.push_str("</p>");
    }
    if html.is_empty() {
        html.push_str("<p></p>");
    }
    html
}

fn split_paragraphs(text: &str) -> Vec<&str> {
    let trimmed = text.trim_matches('\n');
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed.split("\n\n").collect()
}

fn linkify_and_escape(line: &str) -> String {
    let mut out = String::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(url_len) = url_at(&line[i..]) {
            let url = &line[i..i + url_len];
            out.push_str("<a href=\"");
            escape_attr(url, &mut out);
            out.push_str("\">");
            escape_text(url, &mut out);
            out.push_str("</a>");
            i += url_len;
            continue;
        }
        let ch = line[i..].chars().next().unwrap_or('\u{fffd}');
        escape_char(ch, &mut out, false);
        i += ch.len_utf8();
    }
    out
}

fn url_at(input: &str) -> Option<usize> {
    let starts = |scheme: &str| {
        input
            .as_bytes()
            .get(..scheme.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(scheme.as_bytes()))
    };
    let prefix = if starts("https://") {
        8
    } else if starts("http://") {
        7
    } else {
        return None;
    };
    if input.len() <= prefix {
        return None;
    }
    let rest = &input[prefix..];
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')'))
        .unwrap_or(rest.len());
    let mut len = prefix + end;
    while len > prefix {
        let last = input[..len].chars().next_back()?;
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') {
            len -= last.len_utf8();
        } else {
            break;
        }
    }
    (len > prefix).then_some(len)
}

pub fn escape_text(input: &str, out: &mut String) {
    for ch in input.chars() {
        escape_char(ch, out, false);
    }
}

pub fn escape_attr(input: &str, out: &mut String) {
    for ch in input.chars() {
        escape_char(ch, out, true);
    }
}

fn escape_char(ch: char, out: &mut String, attr: bool) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' if attr => out.push_str("&quot;"),
        _ => out.push(ch),
    }
}
