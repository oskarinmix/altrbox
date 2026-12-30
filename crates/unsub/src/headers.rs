use altrbox_core::types::{UnsubscribeHeaders, UnsubscribeMethod};
use url::Url;

pub(crate) const ONE_CLICK: &str = "List-Unsubscribe=One-Click";

pub(crate) fn web_url(raw: &str) -> Option<Url> {
    if raw.chars().any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\') {
        return None;
    }
    let (_, authority_and_path) = raw.split_once("://")?;
    let authority = authority_and_path.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Some(url)
    } else {
        None
    }
}

pub(crate) fn method(headers: &UnsubscribeHeaders) -> UnsubscribeMethod {
    let one_click = headers.dkim_pass
        && headers.list_unsubscribe_post.as_deref().is_some_and(|value| value.trim() == ONE_CLICK);
    let mut browser = None;
    let mut mail = None;

    for raw in headers
        .list_unsubscribe
        .split('<')
        .skip(1)
        .filter_map(|part| part.split_once('>').map(|(url, _)| url.trim()))
    {
        if let Some(url) = web_url(raw) {
            if let Some(domain) = url.host_str() {
                if one_click && url.scheme() == "https" {
                    return UnsubscribeMethod::OneClick { domain: domain.into(), url: url.into() };
                }
                browser.get_or_insert_with(|| UnsubscribeMethod::Browser {
                    domain: domain.into(),
                    url: url.to_string(),
                });
            }
        } else if mail.is_none()
            && !raw.chars().any(|ch| ch.is_whitespace() || ch.is_control())
            && let Ok(url) = Url::parse(raw)
            && url.scheme() == "mailto"
            && url.cannot_be_a_base()
            && let Some((local, domain)) = url.path().rsplit_once('@')
            && !local.is_empty()
            && !domain.is_empty()
        {
            mail = Some(UnsubscribeMethod::Mail { address: url.path().into() });
        }
    }
    browser.or(mail).unwrap_or(UnsubscribeMethod::None)
}
