use altrbox_core::{
    error::Result,
    types::{RemoteFlags, RemoteMessage, UnsubscribeHeaders},
};
use async_imap::imap_proto::{AttributeValue, MessageSection, SectionPath};
use mail_parser::{HeaderForm, HeaderName, MessageParser};

use crate::connect::network;

#[derive(Default)]
pub(crate) struct ParsedHeaders {
    pub(crate) name: Option<String>,
    pub(crate) address: String,
    pub(crate) subject: String,
    pub(crate) date: Option<i64>,
    pub(crate) unsubscribe: Option<UnsubscribeHeaders>,
}

pub(crate) fn parse_headers(raw: &[u8]) -> ParsedHeaders {
    let parser = MessageParser::default()
        .header(HeaderName::ListUnsubscribe, HeaderForm::Text)
        .header(HeaderName::ListUnsubscribePost, HeaderForm::Text);
    let Some(message) = parser.parse_headers(raw) else {
        return ParsedHeaders::default();
    };
    let from = message.from().and_then(|list| list.first());
    let headers = message.headers();
    let text = |name| headers.value(name).and_then(|value| value.as_text()).map(str::to_owned);
    ParsedHeaders {
        name: from.and_then(|from| from.name()).map(str::to_owned),
        address: from.and_then(|from| from.address()).unwrap_or_default().to_owned(),
        subject: message.subject().unwrap_or_default().to_owned(),
        date: message.date().map(|date| date.to_timestamp()),
        unsubscribe: text(HeaderName::ListUnsubscribe).map(|list_unsubscribe| UnsubscribeHeaders {
            list_unsubscribe,
            list_unsubscribe_post: text(HeaderName::ListUnsubscribePost),
            dkim_pass: headers
                .all(HeaderName::AuthenticationResults)
                .filter_map(|header| std::str::from_utf8(header.raw_value()).ok())
                .find_map(google_dkim)
                .unwrap_or(false),
        }),
    }
}

fn google_dkim(value: &str) -> Option<bool> {
    let (server, results) = value.split_once(';')?;
    if !server.split_ascii_whitespace().next()?.eq_ignore_ascii_case("mx.google.com") {
        return None;
    }
    // Los puntos y coma dentro de comentarios y cadenas no separan resultados.
    let mut depth: usize = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 0;
    for (end, ch) in results.char_indices().chain([(results.len(), ';')]) {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if quoted || depth > 0 => escaped = true,
            '"' if depth == 0 => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth = depth.saturating_sub(1),
            ';' if !quoted && depth == 0 => {
                let result = results[start..end].trim_start();
                if let Some((method, outcome)) = result.split_once('=')
                    && method.trim_end().eq_ignore_ascii_case("dkim")
                    && outcome
                        .trim_start()
                        .split([' ', '\t', '\r', '\n', '('])
                        .next()
                        .is_some_and(|token| token.eq_ignore_ascii_case("pass"))
                {
                    return Some(true);
                }
                start = end + 1;
            }
            _ => {}
        }
    }
    Some(false)
}

pub(crate) fn uid(attrs: &[AttributeValue<'_>]) -> Option<u32> {
    attrs.iter().find_map(|attr| match attr {
        AttributeValue::Uid(uid) => Some(*uid),
        _ => None,
    })
}

pub(crate) fn body(attrs: &[AttributeValue<'_>]) -> Option<Vec<u8>> {
    attrs.iter().find_map(|attr| match attr {
        AttributeValue::BodySection { section: None, index: None, data: Some(data) } => {
            Some(data.to_vec())
        }
        _ => None,
    })
}

fn labels<'a>(attrs: &'a [AttributeValue<'_>]) -> Option<&'a [std::borrow::Cow<'a, str>]> {
    attrs.iter().find_map(|attr| match attr {
        AttributeValue::GmailLabels(labels) => Some(labels.as_slice()),
        _ => None,
    })
}

/// `name` va sin barra. Gmail manda `"\\\\Inbox"`: `imap-proto` quita las comillas pero deja la
/// barra doble. Sin ninguna barra es una etiqueta del usuario.
fn has_system_label(labels: &[std::borrow::Cow<'_, str>], name: &str) -> bool {
    labels.iter().any(|label| {
        label
            .strip_prefix('\\')
            .is_some_and(|rest| rest.strip_prefix('\\').unwrap_or(rest).eq_ignore_ascii_case(name))
    })
}

pub(crate) fn flags(uid: u32, attrs: &[AttributeValue<'_>]) -> Option<RemoteFlags> {
    let labels = labels(attrs)?;
    let flags = attrs.iter().find_map(|attr| match attr {
        AttributeValue::Flags(flags) => Some(flags),
        _ => None,
    })?;
    let has_flag = |name| flags.iter().any(|flag| flag.eq_ignore_ascii_case(name));
    let in_inbox = has_system_label(labels, "Inbox");
    Some(RemoteFlags {
        uid,
        seen: has_flag("\\Seen"),
        flagged: has_flag("\\Flagged"),
        in_inbox,
        outgoing: !in_inbox
            && (has_system_label(labels, "Sent") || has_system_label(labels, "Draft")),
    })
}

pub(crate) fn message(uid: u32, attrs: &[AttributeValue<'_>]) -> Result<Option<RemoteMessage>> {
    let Some(gmail_id) = attrs.iter().find_map(|attr| match attr {
        AttributeValue::GmailMsgId(id) => Some(*id),
        _ => None,
    }) else {
        // Una actualización espontánea puede contener solamente los indicadores.
        return Ok(None);
    };
    let flags = flags(uid, attrs).ok_or_else(network)?;
    let mut date = None;
    let mut size = None;
    let mut headers = None;
    for attr in attrs {
        match attr {
            AttributeValue::InternalDate(value) => {
                date = chrono::DateTime::parse_from_str(value, "%e-%b-%Y %H:%M:%S %z")
                    .ok()
                    .map(|value| value.timestamp());
            }
            AttributeValue::Rfc822Size(value) => size = Some(*value),
            AttributeValue::BodySection {
                section: Some(SectionPath::Full(MessageSection::Header)),
                data,
                ..
            } => headers = Some(data.as_deref().map(parse_headers).unwrap_or_default()),
            _ => {}
        }
    }
    let headers = headers.ok_or_else(network)?;
    // Un correo con la fecha dañada no debe impedir la lectura de los demás.
    let date = date.or(headers.date).unwrap_or_default();
    Ok(Some(RemoteMessage {
        uid,
        gmail_id,
        from_name: headers.name,
        from_address: headers.address,
        subject: headers.subject,
        date,
        size: size.ok_or_else(network)?,
        seen: flags.seen,
        flagged: flags.flagged,
        in_inbox: flags.in_inbox,
        outgoing: flags.outgoing,
        unsubscribe: headers.unsubscribe,
    }))
}
