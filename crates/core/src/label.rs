//! Gmail label names.

/// Names Gmail reserves for its folders.
const RESERVED: &[&str] = &[
    "all mail",
    "bin",
    "chats",
    "drafts",
    "important",
    "inbox",
    "scheduled",
    "sent",
    "snoozed",
    "spam",
    "starred",
    "trash",
    "unread",
    "[gmail]",
    "[google mail]",
];
const MAX_CHARS: usize = 225;

/// Name ready to use, or `None` if it cannot be a user label.
/// A backslash `\` is always rejected: Gmail reads `\Trash` as a move to the trash.
pub fn clean_label(raw: &str) -> Option<String> {
    let name = raw.trim();
    let first = name.split('/').next().unwrap_or_default().trim().to_lowercase();
    let valid = name.chars().count() <= MAX_CHARS
        && !name.contains(|c: char| c == '\\' || c.is_control())
        && name.split('/').all(|part| !part.trim().is_empty())
        && !RESERVED.contains(&first.as_str());
    valid.then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_accepts_system_labels() {
        assert_eq!(clean_label("  Zelle/Enviados "), Some("Zelle/Enviados".into()));
        assert_eq!(clean_label("Año & \"más\""), Some("Año & \"más\"".into()));
        for bad in ["", " ", "\\Trash", "a\\b", "INBOX", "inbox/x", "Trash", "Spam"] {
            assert_eq!(clean_label(bad), None, "{bad}");
        }
        for bad in ["[Gmail]/Papelera", "a//b", "/a", "a/", "a\r\nb"] {
            assert_eq!(clean_label(bad), None, "{bad}");
        }
        assert_eq!(clean_label(&"a".repeat(226)), None);
    }
}
