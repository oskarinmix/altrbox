//! Pure rules about senders.

use std::collections::HashMap;

use crate::types::{MessageRow, MessageSearch, SenderGroup};

const PERSONAL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "outlook.es",
    "hotmail.com",
    "hotmail.es",
    "live.com",
    "msn.com",
    "yahoo.com",
    "yahoo.es",
    "ymail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "aol.com",
    "proton.me",
    "protonmail.com",
    "gmx.com",
    "gmx.net",
    "gmx.es",
    "mail.com",
    "zoho.com",
    "fastmail.com",
    "hey.com",
    "tutanota.com",
    "yandex.com",
    "qq.com",
    "163.com",
];

const TRANSACTIONAL_WORDS: &[&str] = &[
    "recibo",
    "recibos",
    "factura",
    "facturas",
    "pedido",
    "pedidos",
    "código",
    "codigo",
    "verificación",
    "verificacion",
    "contraseña",
    "reserva",
    "envío",
    "envio",
    "enviado",
    "pago",
    "transferencia",
    "compra",
    "invoice",
    "receipt",
    "receipts",
    "order",
    "orders",
    "verification",
    "password",
    "booking",
    "reservation",
    "shipped",
    "delivery",
    "delivered",
    "tracking",
    "payment",
    "refund",
    "otp",
    "2fa",
    "passcode",
];

const TRANSACTIONAL_PHRASES: &[&str] =
    &["security code", "sign-in code", "login code", "one-time", "inicio de sesión"];

/// Lowercase, without spaces or `<>`. Empty if not shaped like `user@domain`.
pub fn normalize_address(raw: &str) -> String {
    let address = raw.trim().trim_matches(|c| c == '<' || c == '>').trim().to_lowercase();
    match address.rsplit_once('@') {
        Some((user, domain))
            if !user.is_empty()
                && !domain.is_empty()
                && !address.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            address
        }
        _ => String::new(),
    }
}

/// Key for grouping by domain. Takes an already normalized address.
pub fn domain_key(address: &str) -> String {
    let Some((_, domain)) = address.rsplit_once('@') else { return String::new() };
    let registrable = psl::domain_str(domain).unwrap_or(domain);
    if is_personal_domain(registrable) { address.to_owned() } else { registrable.to_owned() }
}

/// `gmail.com`, `outlook.com`…: each address is a different person.
pub fn is_personal_domain(domain: &str) -> bool {
    PERSONAL_DOMAINS.contains(&domain)
}

/// Sender that is almost never opened: at least 5 messages and 9 in 10 unopened. Pinned and
/// protected ones are not suggested, because the user already said they matter.
pub fn is_suggestion(group: &SenderGroup) -> bool {
    group.count >= 5
        && u64::from(group.unread) * 10 >= u64::from(group.count) * 9
        && !group.protected
        && !group.pinned
        && !group.key.is_empty()
}

/// `true` if the subject looks like a receipt, invoice, order or code. Prefers to over-warn.
pub fn looks_transactional(subject: &str) -> bool {
    let subject = subject.to_lowercase();
    TRANSACTIONAL_PHRASES.iter().any(|p| subject.contains(p))
        || subject.split(|c: char| !c.is_alphanumeric()).any(|w| TRANSACTIONAL_WORDS.contains(&w))
}

/// Lowercase and without accents, for comparison.
fn fold(text: &str) -> String {
    let plain = |c| match c {
        'á' | 'à' => 'a',
        'é' | 'è' => 'e',
        'í' => 'i',
        'ó' | 'ò' => 'o',
        'ú' | 'ü' => 'u',
        other => other,
    };
    // Some mail carries the accent as a separate character.
    let accent = |c: &char| matches!(c, '\u{300}' | '\u{301}' | '\u{308}');
    text.to_lowercase().chars().filter(|c| !accent(c)).map(plain).collect()
}

/// Messages containing all the words, or the others if `exclude`. Ignores case
/// and accents. No words: all.
pub fn message_filter(search: Option<&MessageSearch>) -> impl Fn(&MessageRow) -> bool {
    let exclude = search.is_some_and(|s| s.exclude);
    let text = search.map_or("", |s| s.text.as_str());
    let words: Vec<String> = text.split_whitespace().map(fold).collect();
    move |row| {
        words.is_empty() || {
            let name = row.name.as_deref().unwrap_or("");
            let text = fold(&format!("{}\n{name}\n{}", row.subject, row.address));
            words.iter().all(|word| text.contains(word)) != exclude
        }
    }
}

/// Splits the address groups, already sorted, into the domains that gather several.
pub fn nest_addresses(domains: &mut [SenderGroup], addresses: Vec<SenderGroup>) {
    let index: HashMap<String, usize> = domains
        .iter()
        .enumerate()
        // Without a domain there are no subgroups: its empty key is also that of an address.
        .filter(|(_, domain)| !domain.key.is_empty() && domain.addresses.len() > 1)
        .map(|(at, domain)| (domain.key.clone(), at))
        .collect();
    for address in addresses {
        if let Some(&at) = index.get(&domain_key(&address.key)) {
            domains[at].subgroups.push(address);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_addresses() {
        assert_eq!(normalize_address(" <News@Tienda.COM> "), "news@tienda.com");
        for bad in ["", "sin-arroba", "@tienda.com", "ana@", "a b@c.com"] {
            assert_eq!(normalize_address(bad), "", "{bad}");
        }
    }

    #[test]
    fn groups_by_registrable_domain_except_personal_mail() {
        assert_eq!(domain_key("a@news.tienda.co.uk"), "tienda.co.uk");
        assert_eq!(domain_key("b@tienda.co.uk"), "tienda.co.uk");
        assert_eq!(domain_key("ana@gmail.com"), "ana@gmail.com");
        assert_eq!(domain_key(""), "");
    }

    #[test]
    fn folds_accents_written_as_separate_characters() {
        assert_eq!(fold("U\u{301}ltimo ENVI\u{301}O"), fold("último envío"));
    }

    #[test]
    fn detects_transactional_subjects_by_whole_word() {
        for yes in ["Tu pedido 1234", "FACTURA de enero", "Your security code is 1", "Código: 99"]
        {
            assert!(looks_transactional(yes), "{yes}");
        }
        for no in ["Rebajas de invierno", "Cross-border news", "Novedades", ""] {
            assert!(!looks_transactional(no), "{no}");
        }
    }
}
