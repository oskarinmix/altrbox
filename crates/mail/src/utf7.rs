//! UTF-7 modificado (RFC 3501, 5.1.3): así viajan los nombres de carpetas y etiquetas.

use base64::{
    Engine,
    alphabet::IMAP_MUTF7,
    engine::general_purpose::{GeneralPurpose, NO_PAD},
};

const CODEC: GeneralPurpose = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);

pub(crate) fn encode(text: &str) -> String {
    let mut out = String::new();
    let mut wide = String::new();
    let flush = |wide: &mut String, out: &mut String| {
        if !wide.is_empty() {
            let bytes: Vec<u8> = wide.encode_utf16().flat_map(u16::to_be_bytes).collect();
            out.push_str(&format!("&{}-", CODEC.encode(bytes)));
            wide.clear();
        }
    };
    for c in text.chars() {
        if matches!(c, ' '..='~') {
            flush(&mut wide, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            wide.push(c);
        }
    }
    flush(&mut wide, &mut out);
    out
}

/// `None` si está mal codificado.
pub(crate) fn decode(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((plain, tail)) = rest.split_once('&') {
        out.push_str(plain);
        let (coded, tail) = tail.split_once('-')?;
        if coded.is_empty() {
            out.push('&');
        } else {
            let bytes = CODEC.decode(coded).ok().filter(|bytes| bytes.len() % 2 == 0)?;
            let units: Vec<u16> =
                bytes.chunks(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
            out.push_str(&String::from_utf16(&units).ok()?);
        }
        rest = tail;
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_names_both_ways() {
        for (text, coded) in [
            ("Compras", "Compras"),
            ("Todos y más", "Todos y m&AOE-s"),
            ("Tom & Ana", "Tom &- Ana"),
            ("~peter/mail/台北/日本語", "~peter/mail/&U,BTFw-/&ZeVnLIqe-"),
            ("😀", "&2D3eAA-"),
        ] {
            assert_eq!(encode(text), coded);
            assert_eq!(decode(coded).as_deref(), Some(text));
        }
        for bad in ["a&", "&A-", "&2D0-"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
