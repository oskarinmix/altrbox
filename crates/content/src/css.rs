//! Limpieza de atributos `style` con el analizador CSS.

use std::collections::HashSet;
use std::sync::OnceLock;

use cssparser::{Parser, ToCss, Token};

const ALLOWED_PROPERTIES: &[&str] = &[
    "background",
    "background-color",
    "border",
    "border-bottom",
    "border-collapse",
    "border-color",
    "border-left",
    "border-right",
    "border-spacing",
    "border-style",
    "border-top",
    "border-width",
    "color",
    "display",
    "float",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "text-align",
    "text-decoration",
    "text-indent",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
];

pub const ALLOWED_FOR_AMMONIA: &[&str] = ALLOWED_PROPERTIES;

fn allowed() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| ALLOWED_PROPERTIES.iter().copied().collect())
}

/// Conserva declaraciones seguras de color, tamaño y alineación. Quita `url()`, `@import` y escapes.
pub fn sanitize_style_attribute(style: &str) -> Option<String> {
    let mut parser = Parser::new(style);
    let mut kept = Vec::new();

    while !parser.is_exhausted() {
        parser.skip_whitespace();
        if parser.is_exhausted() {
            break;
        }
        let state = parser.state();
        if matches!(parser.next_including_whitespace(), Ok(Token::Semicolon)) {
            continue;
        }
        parser.reset(&state);
        let Ok(name) = parser.expect_ident_cloned() else {
            skip_declaration(&mut parser);
            continue;
        };
        if parser.expect_colon().is_err() {
            skip_declaration(&mut parser);
            continue;
        }

        let property = name.to_ascii_lowercase();
        let mut value = String::new();
        let mut dangerous = false;
        loop {
            let token = match parser.next_including_whitespace_and_comments() {
                Ok(Token::Semicolon) | Err(_) => break,
                Ok(token) => token.clone(),
            };
            if token_loads_remote(&token, &mut parser) {
                dangerous = true;
            }
            if token.to_css(&mut value).is_err() {
                dangerous = true;
            }
        }

        if dangerous || !allowed().contains(property.as_str()) {
            continue;
        }
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        kept.push(format!("{property}:{value}"));
    }

    if kept.is_empty() { None } else { Some(kept.join(";")) }
}

fn skip_declaration(parser: &mut Parser<'_>) {
    loop {
        let token = match parser.next_including_whitespace_and_comments() {
            Ok(Token::Semicolon) | Err(_) => break,
            Ok(token) => token.clone(),
        };
        if is_nested_block(&token) {
            let _ = parser.parse_nested_block(|nested| {
                skip_declaration(nested);
                Ok::<_, cssparser::ParseError<()>>(())
            });
        }
    }
}

fn is_nested_block(token: &Token<'_>) -> bool {
    matches!(
        token,
        Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock
    )
}

fn token_loads_remote(token: &Token<'_>, parser: &mut Parser<'_>) -> bool {
    match token {
        Token::UnquotedUrl(_) | Token::BadUrl(_) | Token::AtKeyword(_) => true,
        Token::Function(name) => {
            let lowered = name.to_ascii_lowercase();
            if matches!(lowered.as_str(), "url" | "expression" | "image-set" | "-webkit-image-set")
            {
                let _ = parser.parse_nested_block(|nested| {
                    consume_nested(nested);
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                return true;
            }
            parser
                .parse_nested_block(|nested| {
                    Ok::<_, cssparser::ParseError<()>>(value_loads_remote(nested))
                })
                .unwrap_or(true)
        }
        Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => parser
            .parse_nested_block(|nested| {
                Ok::<_, cssparser::ParseError<()>>(value_loads_remote(nested))
            })
            .unwrap_or(true),
        _ => false,
    }
}

fn value_loads_remote(parser: &mut Parser<'_>) -> bool {
    let mut found = false;
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        let token = token.clone();
        if token_loads_remote(&token, parser) {
            found = true;
        }
    }
    found
}

fn consume_nested(parser: &mut Parser<'_>) {
    while parser.next_including_whitespace_and_comments().is_ok() {}
}
