//! Reglas puras sobre remitentes.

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

/// Minúsculas y sin espacios ni `<>`. Vacío si no tiene forma `usuario@dominio`.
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

/// Clave para agrupar por dominio. Recibe una dirección ya normalizada.
pub fn domain_key(address: &str) -> String {
    let Some((_, domain)) = address.rsplit_once('@') else { return String::new() };
    let registrable = psl::domain_str(domain).unwrap_or(domain);
    if is_personal_domain(registrable) { address.to_owned() } else { registrable.to_owned() }
}

/// `gmail.com`, `outlook.com`…: detrás de cada dirección hay una persona distinta.
pub fn is_personal_domain(domain: &str) -> bool {
    PERSONAL_DOMAINS.contains(&domain)
}

/// Remitente que casi nunca se abre: al menos 5 correos y 9 de cada 10 sin abrir. Lo fijado y lo
/// protegido no se sugiere, porque el usuario ya dijo que le importa.
pub fn is_suggestion(group: &SenderGroup) -> bool {
    group.count >= 5
        && u64::from(group.unread) * 10 >= u64::from(group.count) * 9
        && !group.protected
        && !group.pinned
        && !group.key.is_empty()
}

/// `true` si el asunto parece de recibo, factura, pedido o código. Prefiere avisar de más.
pub fn looks_transactional(subject: &str) -> bool {
    let subject = subject.to_lowercase();
    TRANSACTIONAL_PHRASES.iter().any(|p| subject.contains(p))
        || subject.split(|c: char| !c.is_alphanumeric()).any(|w| TRANSACTIONAL_WORDS.contains(&w))
}

/// En minúsculas y sin tildes, para comparar.
fn fold(text: &str) -> String {
    let plain = |c| match c {
        'á' | 'à' => 'a',
        'é' | 'è' => 'e',
        'í' => 'i',
        'ó' | 'ò' => 'o',
        'ú' | 'ü' => 'u',
        other => other,
    };
    // Algunos correos traen la tilde como un carácter aparte.
    let accent = |c: &char| matches!(c, '\u{300}' | '\u{301}' | '\u{308}');
    text.to_lowercase().chars().filter(|c| !accent(c)).map(plain).collect()
}

/// Correos que contienen todas las palabras, o los demás si `exclude`. No distingue mayúsculas
/// ni tildes. Sin palabras: todos.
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

/// Reparte los grupos por dirección, ya ordenados, dentro de los dominios que reúnen varias.
pub fn nest_addresses(domains: &mut [SenderGroup], addresses: Vec<SenderGroup>) {
    let index: HashMap<String, usize> = domains
        .iter()
        .enumerate()
        // Sin dominio no hay subgrupos: su clave vacía es también la de una dirección.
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
