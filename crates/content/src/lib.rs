//! Interpretación del correo y limpieza de su HTML.

mod css;
mod html;
mod names;
mod text;

use std::collections::HashMap;

use altrbox_core::{AttachmentInfo, ContentRenderer, FetchedImage, RenderedMessage, Result};
use mail_parser::{MessageParser, PartKind};

use crate::html::{InlineImage, apply_fetched_images, rewrite_html, sanitize_html};
use crate::names::{mime_of, sanitize_attachment_name};
use crate::text::plain_text_to_html;

/// Convierte un correo crudo en HTML seguro para el lector.
#[derive(Debug, Default, Clone, Copy)]
pub struct HtmlRenderer;

impl HtmlRenderer {
    pub fn new() -> Self {
        Self
    }
}

impl ContentRenderer for HtmlRenderer {
    fn render(&self, raw: &[u8]) -> Result<RenderedMessage> {
        Ok(render_message(raw))
    }

    fn with_images(&self, html: &str, images: &[FetchedImage]) -> String {
        let packed: Vec<_> = images
            .iter()
            .map(|image| (image.url.clone(), image.mime.clone(), image.bytes.clone()))
            .collect();
        apply_fetched_images(html, &packed)
    }
}

fn render_message(raw: &[u8]) -> RenderedMessage {
    let Some(message) = MessageParser::new().parse(raw) else {
        return RenderedMessage {
            html: String::new(),
            remote_images: Vec::new(),
            attachments: Vec::new(),
        };
    };

    let cid_images = collect_cid_images(&message);
    let source = extract_body(&message);
    let rewritten = rewrite_html(&source, cid_images);
    let html = sanitize_html(&rewritten.html);
    RenderedMessage {
        html,
        remote_images: rewritten.remote_images,
        attachments: collect_attachments(&message),
    }
}

fn extract_body(message: &mail_parser::Message<'_>) -> String {
    let html_parts: Vec<String> = message
        .html_body()
        .filter(|part| matches!(part.kind(), PartKind::Html))
        .filter_map(|part| part.text().map(|text| text.into_owned()))
        .collect();
    if !html_parts.is_empty() {
        return html_parts.join("");
    }

    let mut text = String::new();
    for part in message.text_bodies() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&part);
    }
    if text.is_empty()
        && let Some(body) = message.body_text(0)
    {
        text = body.into_owned();
    }
    plain_text_to_html(&text)
}

fn collect_cid_images(message: &mail_parser::Message<'_>) -> HashMap<String, InlineImage> {
    let mut images = HashMap::new();
    for part in message.parts() {
        let Some(cid) = part.content_id() else {
            continue;
        };
        let Some(content_type) = part.content_type() else {
            continue;
        };
        let mime = mime_of(Some(content_type.ctype()), content_type.subtype());
        if !html::is_safe_image_mime(&mime) {
            continue;
        }
        let key = cid.trim().trim_matches(|c| c == '<' || c == '>').to_string();
        if key.is_empty() {
            continue;
        }
        images.insert(key, InlineImage { mime, bytes: part.decoded().into_owned() });
    }
    images
}

fn collect_attachments(message: &mail_parser::Message<'_>) -> Vec<AttachmentInfo> {
    message
        .attachments()
        .map(|part| {
            let mime = part
                .content_type()
                .map(|ct| mime_of(Some(ct.ctype()), ct.subtype()))
                .unwrap_or_else(|| "application/octet-stream".to_string());
            AttachmentInfo {
                name: sanitize_attachment_name(part.attachment_name()),
                mime,
                size: part.decoded_len() as u64,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
