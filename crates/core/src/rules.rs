//! Reglas automáticas: limpieza de lo que escribe el usuario y a qué correos se aplican.

use crate::{
    label::clean_label,
    sender::{is_personal_domain, message_filter, normalize_address},
    types::{MessageRow, MessageSearch, RuleAction, RuleDraft},
};

/// Dirección o dominio, tal como se compara. Acepta lo que se suele pegar: `@banco.com`,
/// `*.banco.com`, `https://www.banco.com/inicio`. `None` si no nombra un remitente concreto;
/// un sufijo público (`com`, `co.uk`) tampoco, porque alcanzaría a medio mundo.
pub fn clean_sender(raw: &str) -> Option<String> {
    let text = raw.trim().to_lowercase();
    let text = text.trim_start_matches("https://").trim_start_matches("http://");
    let text = text.trim_start_matches('*').trim_start_matches(['@', '.']);
    let text = text.split(['/', '?', '#']).next().unwrap_or_default();
    if text.contains('@') || text.contains(['<', '>']) {
        return Some(normalize_address(text)).filter(|address| !address.is_empty());
    }
    let domain = text.strip_prefix("www.").unwrap_or(text).trim_end_matches('.');
    let valid = domain.split('.').count() > 1
        && domain
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && psl::domain_str(domain).is_some();
    valid.then(|| domain.to_owned())
}

/// Regla lista para guardar, o `None` si no vale. Exige un remitente o un texto que contengan:
/// con solo «no contiene» alcanzaría a casi todo el correo.
pub fn clean_rule(draft: &RuleDraft) -> Option<RuleDraft> {
    let mut senders: Vec<String> = Vec::new();
    for raw in draft.senders.iter().filter(|raw| !raw.trim().is_empty()) {
        let sender = clean_sender(raw)?;
        if !senders.contains(&sender) {
            senders.push(sender);
        }
    }
    let search = draft.search.as_ref().and_then(|search| {
        let text = search.text.trim();
        (!text.is_empty()).then(|| MessageSearch { text: text.to_owned(), exclude: search.exclude })
    });
    if senders.is_empty() && search.as_ref().is_none_or(|search| search.exclude) {
        return None;
    }
    let action = match &draft.action {
        // Bloquear gmail.com entero se llevaría los correos de cualquier persona.
        RuleAction::Trash { .. } if senders.iter().any(|sender| is_personal_domain(sender)) => {
            return None;
        }
        RuleAction::Trash { keep_transactional } => {
            RuleAction::Trash { keep_transactional: *keep_transactional }
        }
        RuleAction::Organize { label, archive, mark_seen } => {
            let label = match label.as_deref().map(str::trim).filter(|label| !label.is_empty()) {
                Some(label) => Some(clean_label(label)?),
                None => None,
            };
            if label.is_none() && !archive && !mark_seen {
                return None;
            }
            RuleAction::Organize { label, archive: *archive, mark_seen: *mark_seen }
        }
    };
    Some(RuleDraft { enabled: draft.enabled, senders, search, action })
}

/// Correos a los que se aplica una regla ya limpia. Un dominio incluye sus subdominios.
/// No mira si está activa, ni si el correo está protegido, destacado o parece un recibo.
pub fn rule_filter(rule: &RuleDraft) -> impl Fn(&MessageRow) -> bool {
    let found = message_filter(rule.search.as_ref());
    move |row| {
        (rule.senders.is_empty() || rule.senders.iter().any(|it| sent_by(&row.address, it)))
            && found(row)
    }
}

fn sent_by(address: &str, sender: &str) -> bool {
    if sender.contains('@') {
        return address == sender;
    }
    let domain = address.rsplit_once('@').map_or("", |(_, domain)| domain);
    domain == sender || domain.strip_suffix(sender).is_some_and(|rest| rest.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(senders: &[&str], text: &str, exclude: bool, action: RuleAction) -> RuleDraft {
        RuleDraft {
            enabled: true,
            senders: senders.iter().map(|sender| sender.to_string()).collect(),
            search: Some(MessageSearch { text: text.into(), exclude }),
            action,
        }
    }
    fn label(name: &str) -> RuleAction {
        RuleAction::Organize { label: Some(name.into()), archive: false, mark_seen: false }
    }
    const TRASH: RuleAction = RuleAction::Trash { keep_transactional: true };

    fn row(address: &str, subject: &str) -> MessageRow {
        MessageRow {
            id: 1,
            account_id: 1,
            uid: 1,
            address: address.into(),
            name: None,
            subject: subject.into(),
            date: 0,
            size: 0,
            seen: false,
            flagged: false,
            in_inbox: true,
            transactional: false,
        }
    }

    #[test]
    fn understands_pasted_senders() {
        for raw in [
            "banco.com",
            " @Banco.com ",
            "*.banco.com",
            "*@banco.com",
            "https://www.banco.com/x?y",
            "banco.com.",
        ] {
            assert_eq!(clean_sender(raw).as_deref(), Some("banco.com"), "{raw}");
        }
        assert_eq!(clean_sender("Avisos@Banco.com").as_deref(), Some("avisos@banco.com"));
        assert_eq!(clean_sender("mail.banco.co.uk").as_deref(), Some("mail.banco.co.uk"));
        for bad in ["", "banco", "com", "co.uk", "a b.com", "ana@", "<>", "banco..com"] {
            assert_eq!(clean_sender(bad), None, "{bad}");
        }
    }

    #[test]
    fn rejects_rules_that_would_reach_almost_everything_or_do_nothing() {
        let good = draft(&["Banco.com", "", "@banco.com"], "  ", true, label(" Bancos "));
        let clean = clean_rule(&good).unwrap();
        assert_eq!(clean.senders, ["banco.com"]);
        assert_eq!((clean.search, clean.action), (None, label("Bancos")));
        assert!(clean_rule(&draft(&[], "boletín", false, TRASH)).is_some());
        assert!(clean_rule(&draft(&["gmail.com"], "", false, label("Gente"))).is_some());
        assert!(clean_rule(&draft(&["ana@gmail.com"], "", false, TRASH)).is_some());
        let nothing = RuleAction::Organize { label: None, archive: false, mark_seen: false };
        for bad in [
            draft(&[], "", false, TRASH),
            draft(&[], "Zelle", true, TRASH),
            draft(&["gmail.com"], "", false, TRASH),
            draft(&["banco.com", "no vale"], "", false, TRASH),
            draft(&["banco.com"], "", false, nothing),
            draft(&["banco.com"], "", false, label("\\Trash")),
        ] {
            assert_eq!(clean_rule(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn matches_domains_with_subdomains_and_the_text() {
        let rule = draft(&["banco.com", "ana@gmail.com"], "aviso", false, TRASH);
        let found = rule_filter(&rule);
        for yes in ["a@banco.com", "a@mail.banco.com", "ana@gmail.com"] {
            assert!(found(&row(yes, "Un AVISO")), "{yes}");
            assert!(!found(&row(yes, "Otro")), "{yes}");
        }
        for no in ["a@mibanco.com", "a@banco.com.es", "luis@gmail.com", ""] {
            assert!(!found(&row(no, "aviso")), "{no}");
        }
        let others = draft(&["zelle.com"], "le ha enviado", true, TRASH);
        assert!(rule_filter(&others)(&row("a@zelle.com", "Novedades")));
        assert!(!rule_filter(&others)(&row("a@zelle.com", "Ana le ha enviado 5")));
    }
}
