//! Nombres de adjuntos: decodificados, sin rutas ni caracteres de control.

/// Devuelve un nombre seguro. Si no queda nada usable, `"adjunto"`.
pub fn sanitize_attachment_name(name: Option<&str>) -> String {
    let raw = name.unwrap_or("").trim();
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let cleaned: String = base.chars().filter(|ch| !ch.is_control()).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "adjunto".to_string()
    } else {
        cleaned.to_string()
    }
}

pub fn mime_of(ctype: Option<&str>, subtype: Option<&str>) -> String {
    match (ctype, subtype) {
        (Some(ctype), Some(subtype)) if !ctype.is_empty() && !subtype.is_empty() => {
            format!("{ctype}/{subtype}")
        }
        (Some(ctype), None) if !ctype.is_empty() => ctype.to_string(),
        _ => "application/octet-stream".to_string(),
    }
}
