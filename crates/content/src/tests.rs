use std::time::{Duration, Instant};

use altrbox_core::{ContentRenderer, FetchedImage};

use super::HtmlRenderer;

fn renderer() -> HtmlRenderer {
    HtmlRenderer::new()
}

fn html_mail(html: &str) -> Vec<u8> {
    format!(
        "From: Ana <ana@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         \r\n\
         {html}"
    )
    .into_bytes()
}

fn text_mail(text: &str) -> Vec<u8> {
    format!(
        "From: Ana <ana@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         {text}"
    )
    .into_bytes()
}

fn render_html(html: &str) -> altrbox_core::RenderedMessage {
    renderer().render(&html_mail(html)).expect("render")
}

fn contains_tag(html: &str, tag: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains(&format!("<{tag}")) || lower.contains(&format!("</{tag}"))
}

fn attr_values<'a>(html: &'a str, attr: &str) -> Vec<&'a str> {
    let mut values = Vec::new();
    let lower = html.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let mut from = 0;
    while let Some(pos) = lower[from..].find(&needle) {
        let abs = from + pos;
        if abs > 0 {
            let prev = lower.as_bytes()[abs - 1];
            if prev.is_ascii_alphanumeric() || prev == b'-' {
                from = abs + needle.len();
                continue;
            }
        }
        let start = abs + needle.len();
        let rest = &html[start..];
        let value = if let Some(stripped) = rest.strip_prefix('"') {
            stripped.split('"').next().unwrap_or("")
        } else if let Some(stripped) = rest.strip_prefix('\'') {
            stripped.split('\'').next().unwrap_or("")
        } else {
            rest.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or("")
        };
        values.push(value);
        from = start + value.len();
    }
    values
}

#[test]
fn removes_active_content() {
    let rendered = render_html(
        r#"<html><head>
            <meta charset="utf-8">
            <base href="https://evil.example/">
            <link rel="stylesheet" href="https://evil.example/x.css">
            <style>body{background:url(https://evil.example/p)}</style>
        </head><body>
            <script>alert(1)</script>
            <iframe src="https://evil.example/"></iframe>
            <object data="https://evil.example/"></object>
            <embed src="https://evil.example/">
            <form action="https://evil.example/"><input name="q"><button>Ir</button></form>
            <svg onload="alert(1)"><circle></circle></svg>
            <math><mi>x</mi></math>
            <p onclick="alert(1)" onmouseover="alert(2)">Hola</p>
            <a href="javascript:alert(1)">js</a>
            <a href="data:text/html,hola">data</a>
            <a href="  javascript:alert(1)">js2</a>
        </body></html>"#,
    );
    let html = &rendered.html;
    for tag in [
        "script", "iframe", "object", "embed", "form", "input", "button", "meta", "base", "link",
        "svg", "math",
    ] {
        assert!(!contains_tag(html, tag), "quedó <{tag}> en {html}");
    }
    let lower = html.to_ascii_lowercase();
    assert!(!lower.contains("onclick"), "{html}");
    assert!(!lower.contains("onmouseover"), "{html}");
    assert!(!lower.contains("javascript:"), "{html}");
    for href in attr_values(html, "href") {
        let href = href.trim().to_ascii_lowercase();
        assert!(
            !href.starts_with("javascript:") && !href.starts_with("data:"),
            "enlace peligroso {href} en {html}"
        );
    }
    assert!(html.contains("Hola"), "{html}");
}

#[test]
fn no_remote_requests() {
    let rendered = render_html(
        r#"<table background="https://track.example/bg.png">
            <tr><td background="https://track.example/td.png">
            <img src="https://cdn.example/logo.png" srcset="https://cdn.example/logo2.png 2x" alt="logo">
            <img src="https://cdn.example/logo.png" alt="otra">
            <img src="http://cdn.example/foto.jpg">
            <video poster="https://cdn.example/poster.jpg"></video>
            <p style="color:red; background: url(https://track.example/css.png)">A</p>
            <p style="background-image: \75 rl(https://track.example/esc.png)">B</p>
            <p style="background: u\72 l('https://track.example/esc2.png')">C</p>
            <p style="@import url(https://track.example/x.css); color: blue">D</p>
            </td></tr></table>"#,
    );
    let html = &rendered.html;
    let lower = html.to_ascii_lowercase();
    assert!(!lower.contains("srcset"), "{html}");
    assert!(!lower.contains("poster="), "{html}");
    assert!(!lower.contains("background="), "{html}");
    for src in attr_values(html, "src") {
        let src = src.trim().to_ascii_lowercase();
        assert!(
            !src.starts_with("http://") && !src.starts_with("https://") && !src.starts_with("//"),
            "src remoto {src} en {html}"
        );
    }
    for style in attr_values(html, "style") {
        let compact: String =
            style.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        assert!(!compact.contains("url("), "url en style {style}");
        assert!(!compact.contains("@import"), "@import en style {style}");
        assert!(!compact.contains("\\75"), "escape CSS en {style}");
    }
    assert!(
        html.contains("data-remote-src=\"https://cdn.example/logo.png\"")
            || html.contains("data-remote-src='https://cdn.example/logo.png'"),
        "{html}"
    );
    assert_eq!(
        rendered.remote_images,
        vec!["https://cdn.example/logo.png".to_string(), "http://cdn.example/foto.jpg".to_string()]
    );
}

#[test]
fn with_images_replaces_only_received() {
    let original = concat!(
        r#"<img data-remote-src="https://cdn.example/a.png" alt="a">"#,
        r#"<img data-remote-src="https://cdn.example/b.png?x=1&amp;y=2" alt="b">"#,
        r#"<img data-remote-src="https://cdn.example/c.png" alt="c">"#,
    );
    let images = [
        FetchedImage {
            url: "https://cdn.example/a.png".into(),
            mime: "image/png".into(),
            bytes: vec![1, 2, 3, 4],
        },
        FetchedImage {
            url: "https://cdn.example/b.png?x=1&y=2".into(),
            mime: "image/jpeg".into(),
            bytes: vec![9, 8, 7],
        },
    ];
    let html = renderer().with_images(original, &images);
    assert!(html.contains("src=\"data:image/png;base64,AQIDBA==\""), "{html}");
    assert!(html.contains("src=\"data:image/jpeg;base64,CQgH\""), "{html}");
    assert!(html.contains("data-remote-src=\"https://cdn.example/c.png\""), "{html}");
    assert!(
        !attr_values(&html, "src").iter().any(|src| src.starts_with("https://cdn.example/c.png")),
        "{html}"
    );
    assert!(
        attr_values(&html, "src").iter().any(|src| src.starts_with("data:image/png;base64,")),
        "{html}"
    );
}

#[test]
fn with_images_escapes_url_and_rejects_bad_types() {
    let original = r#"<img data-remote-src="https://cdn.example/x.png?a=&quot;b" alt="x">"#;
    let rejected = [
        FetchedImage {
            url: "https://cdn.example/x.png?a=\"b".into(),
            mime: "image/svg+xml".into(),
            bytes: b"<svg xmlns='http://www.w3.org/2000/svg'></svg>".to_vec(),
        },
        FetchedImage {
            url: "https://cdn.example/x.png?a=\"b".into(),
            mime: "text/html".into(),
            bytes: b"<script>alert(1)</script>".to_vec(),
        },
    ];
    let unchanged = renderer().with_images(original, &rejected);
    assert!(!unchanged.to_ascii_lowercase().contains("src=\"data:"), "{unchanged}");
    assert!(unchanged.contains("data-remote-src="), "{unchanged}");

    let accepted = [FetchedImage {
        url: "https://cdn.example/x.png?a=\"b".into(),
        mime: "image/png".into(),
        bytes: vec![1, 2, 3],
    }];
    let html = renderer().with_images(original, &accepted);
    assert!(html.contains("src=\"data:image/png;base64,AQID\""), "{html}");
    assert!(!attr_values(&html, "src").iter().any(|src| src.starts_with("https://")), "{html}");
}

#[test]
fn cid_images_are_inlined_with_total_limit() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let raw = format!(
        "From: Ana <ana@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/related; boundary=\"rel\"\r\n\
         \r\n\
         --rel\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         \r\n\
         <p><img src=\"cid:logo@altrbox.test\" alt=\"logo\"></p>\r\n\
         --rel\r\n\
         Content-Type: image/png\r\n\
         Content-Transfer-Encoding: base64\r\n\
         Content-ID: <logo@altrbox.test>\r\n\
         \r\n\
         {png}\r\n\
         --rel--\r\n"
    );
    let rendered = renderer().render(raw.as_bytes()).expect("cid");
    assert!(rendered.html.contains("src=\"data:image/png;base64,"), "{}", rendered.html);
    assert!(!rendered.html.to_ascii_lowercase().contains("cid:"), "{}", rendered.html);
    assert!(rendered.remote_images.is_empty());

    let big = vec![0u8; 6 * 1024 * 1024];
    let big_b64 = base64_std(&big);
    let raw_limit = format!(
        "From: Ana <ana@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/related; boundary=\"rel\"\r\n\
         \r\n\
         --rel\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         \r\n\
         <img src=\"cid:one@altrbox.test\" alt=\"1\"><img src=\"cid:two@altrbox.test\" alt=\"2\">\r\n\
         --rel\r\n\
         Content-Type: image/png\r\n\
         Content-Transfer-Encoding: base64\r\n\
         Content-ID: <one@altrbox.test>\r\n\
         \r\n\
         {big_b64}\r\n\
         --rel\r\n\
         Content-Type: image/png\r\n\
         Content-Transfer-Encoding: base64\r\n\
         Content-ID: <two@altrbox.test>\r\n\
         \r\n\
         {big_b64}\r\n\
         --rel--\r\n"
    );
    let limited = renderer().render(raw_limit.as_bytes()).expect("limit");
    let data_count = limited.html.matches("data:image/png;base64,").count();
    assert_eq!(data_count, 1, "{}", limited.html);
}

fn base64_std(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (a << 16) | (b << 8) | c;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[test]
fn links_allow_only_http_https_mailto() {
    let rendered = render_html(
        r#"<a href="https://tienda.example/oferta">https</a>
           <a href="http://tienda.example/oferta">http</a>
           <a href="mailto:hola@example.com">mail</a>
           <a href="ftp://files.example/a">ftp</a>
           <a href="javascript:alert(1)">js</a>
           <a href="data:text/html,hola">data</a>"#,
    );
    let html = &rendered.html;
    assert!(html.contains("href=\"https://tienda.example/oferta\""), "{html}");
    assert!(html.contains("href=\"http://tienda.example/oferta\""), "{html}");
    assert!(html.contains("href=\"mailto:hola@example.com\""), "{html}");
    assert!(html.contains("rel=\"noopener noreferrer\""), "{html}");
    for href in attr_values(html, "href") {
        let href = href.trim().to_ascii_lowercase();
        assert!(
            href.starts_with("http://")
                || href.starts_with("https://")
                || href.starts_with("mailto:"),
            "href no permitido {href} en {html}"
        );
    }
}

#[test]
fn plain_text_is_escaped_with_paragraphs_and_links() {
    let rendered = renderer()
        .render(&text_mail(
            "Hola <b>mundo</b> & amigos\n\nVisita https://tienda.example/oferta hoy.\nSegunda línea.",
        ))
        .expect("texto");
    let html = &rendered.html;
    assert!(html.contains("&lt;b&gt;mundo&lt;/b&gt;"), "{html}");
    assert!(html.contains("&amp;"), "{html}");
    assert!(!html.contains("<b>mundo</b>"), "{html}");
    assert!(html.contains("<p>"), "{html}");
    assert!(html.contains("href=\"https://tienda.example/oferta\""), "{html}");
    assert!(html.contains("Segunda línea") || html.contains("Segunda"), "{html}");
}

#[test]
fn prefers_html_when_both_exist() {
    let raw = b"From: Ana <ana@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/alternative; boundary=\"alt\"\r\n\
         \r\n\
         --alt\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         version texto\r\n\
         --alt\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         \r\n\
         <p>version html</p>\r\n\
         --alt--\r\n";
    let rendered = renderer().render(raw).expect("alt");
    assert!(rendered.html.contains("version html"), "{}", rendered.html);
    assert!(!rendered.html.contains("version texto"), "{}", rendered.html);
}

#[test]
fn keeps_newsletter_layout() {
    let rendered = render_html(
        r##"<table width="600" bgcolor="#f4f1ea" align="center" cellpadding="8">
            <tr>
              <td align="center" style="color:#333333; font-size:18px; text-align:center">
                <font color="#aa3300" size="4">Boletín de invierno</font>
              </td>
            </tr>
           </table>"##,
    );
    let html = rendered.html.to_ascii_lowercase();
    assert!(html.contains("<table"), "{}", rendered.html);
    assert!(html.contains("<td"), "{}", rendered.html);
    assert!(
        html.contains("bgcolor") || html.contains("background-color") || html.contains("#f4f1ea"),
        "{}",
        rendered.html
    );
    assert!(html.contains("align") || html.contains("text-align"), "{}", rendered.html);
    assert!(html.contains("width") || html.contains("600"), "{}", rendered.html);
    assert!(
        html.contains("color") || html.contains("#333") || html.contains("#aa3300"),
        "{}",
        rendered.html
    );
    assert!(
        html.contains("boletín de invierno") || rendered.html.contains("Boletín"),
        "{}",
        rendered.html
    );
}

#[test]
fn attachments_sanitize_names() {
    let raw = b"From: Ana <ana@example.com>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"mix\"\r\n\
         \r\n\
         --mix\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         cuerpo\r\n\
         --mix\r\n\
         Content-Type: application/pdf\r\n\
         Content-Disposition: attachment; filename=\"../../secreto.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         AQID\r\n\
         --mix\r\n\
         Content-Type: image/png\r\n\
         Content-Disposition: attachment; filename=\"=?UTF-8?Q?foto_caf=C3=A9.png?=\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         iVBORw0KGgo=\r\n\
         --mix\r\n\
         Content-Type: application/octet-stream\r\n\
         Content-Disposition: attachment\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         AQIDBA==\r\n\
         --mix\r\n\
         Content-Type: text/plain\r\n\
         Content-Disposition: attachment; filename=\"mal\x01nombre.txt\"\r\n\
         \r\n\
         x\r\n\
         --mix--\r\n";
    let rendered = renderer().render(raw).expect("adjuntos");
    let names: Vec<_> = rendered.attachments.iter().map(|a| a.name.as_str()).collect();
    assert!(names.contains(&"secreto.pdf"), "{:?}", rendered.attachments);
    assert!(
        names.iter().any(|n| n.contains("foto") && n.contains("caf")),
        "{:?}",
        rendered.attachments
    );
    assert!(names.contains(&"adjunto"), "{:?}", rendered.attachments);
    for attachment in &rendered.attachments {
        assert!(!attachment.name.contains('/'), "{}", attachment.name);
        assert!(!attachment.name.contains('\\'), "{}", attachment.name);
        assert!(!attachment.name.chars().any(|c| c.is_control()), "{}", attachment.name);
        assert!(!attachment.mime.is_empty());
        assert!(attachment.size > 0);
    }
}

#[test]
fn robustness_empty_truncated_charset_nested_and_large() {
    let empty = renderer().render(b"").expect("vacío");
    assert!(empty.attachments.is_empty());

    let truncated = renderer()
        .render(b"From: Ana <ana@example.com>\r\nContent-Type: text/html\r\n\r\n<p>hola")
        .expect("truncado");
    assert!(truncated.html.contains("hola"), "{}", truncated.html);

    let unknown = renderer()
        .render(
            b"From: Ana <ana@example.com>\r\nContent-Type: text/plain; charset=x-desconocido\r\n\r\ncafe",
        )
        .expect("charset");
    assert!(unknown.html.contains("cafe"), "{}", unknown.html);

    let latin1 = renderer()
        .render(b"From: Ana <ana@example.com>\r\nContent-Type: text/plain; charset=iso-8859-1\r\n\r\ncaf\xe9")
        .expect("latin1");
    assert!(latin1.html.contains("café") || latin1.html.contains("caf"), "{}", latin1.html);

    let nested = format!("{}hola{}", "<div>".repeat(1500), "</div>".repeat(1500));
    let nested_rendered = renderer().render(&html_mail(&nested)).expect("anidado");
    assert!(nested_rendered.html.contains("hola"), "{}", nested_rendered.html);

    let mut large = String::from("<p>");
    large.push_str(&"x".repeat(10 * 1024 * 1024));
    large.push_str("</p>");
    let start = Instant::now();
    let large_rendered = renderer().render(&html_mail(&large)).expect("grande");
    let elapsed = start.elapsed();
    assert!(large_rendered.html.contains('x'));
    if !cfg!(debug_assertions) {
        assert!(elapsed < Duration::from_secs(5), "tardó {elapsed:?} en release");
    }
}

#[test]
fn keeps_css_functions_and_following_declarations() {
    let rendered = render_html(
        r#"<p style="color:rgb(1, 2, 3); width:calc(100% - (2px * 3)); margin:0">A</p>"#,
    );
    for expected in ["rgb(1, 2, 3)", "calc(100% - (2px * 3))", "margin:0"] {
        assert!(rendered.html.contains(expected), "falta {expected} en {}", rendered.html);
    }
}

#[test]
fn embed_and_empty_svg_do_not_hide_the_rest() {
    let rendered = render_html(r#"<embed src="https://e.example/"><p>uno</p><svg/><p>dos</p>"#);
    assert!(rendered.html.contains("uno"), "{}", rendered.html);
    assert!(rendered.html.contains("dos"), "{}", rendered.html);
}

#[test]
fn deeply_nested_css_does_not_crash() {
    let deep = "(".repeat(200_000);
    for style in [format!("color:{deep}"), format!("color {deep}"), format!("color:a{deep}")] {
        let rendered = render_html(&format!(r#"<p style="{style}">hola</p>"#));
        assert!(rendered.html.contains("hola"));
        assert!(!rendered.html.contains("(("));
    }
}

#[test]
fn many_unclosed_tags_keep_links_and_images() {
    let html = format!(
        "{}<a href=\"https://tienda.example/\">fin</a><img src=\"https://cdn.example/a.png\">",
        "<p>uno<br>".repeat(1000)
    );
    let rendered = render_html(&html);
    assert!(rendered.html.contains("href=\"https://tienda.example/\""));
    assert!(rendered.html.contains("data-remote-src"));
}

#[test]
fn long_accented_line_is_fast() {
    let start = Instant::now();
    renderer().render(&text_mail(&"añ".repeat(400_000))).expect("texto");
    assert!(start.elapsed() < Duration::from_secs(5), "tardó {:?}", start.elapsed());
}
