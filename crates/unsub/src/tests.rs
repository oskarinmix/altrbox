use std::{
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use altrbox_core::{
    error::ErrorCode,
    ports::WebActions,
    types::{UnsubscribeHeaders, UnsubscribeMethod},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    },
};

use crate::{
    WebClient,
    safe_http::{public_ip, validate_addresses},
};

fn headers(value: &str, post: Option<&str>, dkim_pass: bool) -> UnsubscribeHeaders {
    UnsubscribeHeaders {
        list_unsubscribe: value.into(),
        list_unsubscribe_post: post.map(str::to_owned),
        dkim_pass,
    }
}

const POST: &str = "List-Unsubscribe=One-Click";
const URL: &str = "https://unsub.invalid/leave";

#[test]
fn parses_header_variants() {
    let web = WebClient::new().unwrap();
    let value = "<MAILTO:baja@example.invalid?subject=baja>,\r\n  < HTTP://other.invalid >, < HTTPS://BÜCHER.invalid/a >";
    assert_eq!(
        web.unsubscribe_method(&headers(value, Some(POST), true)),
        UnsubscribeMethod::OneClick {
            url: "https://xn--bcher-kva.invalid/a".into(),
            domain: "xn--bcher-kva.invalid".into(),
        }
    );
    assert_eq!(
        web.unsubscribe_method(&headers(value, None, true)),
        UnsubscribeMethod::Browser {
            url: "http://other.invalid/".into(),
            domain: "other.invalid".into(),
        }
    );
    assert_eq!(
        web.unsubscribe_method(&headers("<MAILTO:baja@example.invalid?subject=baja>", None, false)),
        UnsubscribeMethod::Mail { address: "baja@example.invalid".into() }
    );
    assert_eq!(
        web.unsubscribe_method(&headers("<ftp://example.invalid>", None, false)),
        UnsubscribeMethod::None
    );
}

#[test]
fn one_click_needs_everything() {
    let web = WebClient::new().unwrap();
    for (url, post, dkim) in [
        (URL, None, true),
        (URL, Some(POST), false),
        (URL, Some("incorrecto"), true),
        ("http://unsub.invalid/leave", Some(POST), true),
    ] {
        assert!(matches!(
            web.unsubscribe_method(&headers(&format!("<{url}>"), post, dkim)),
            UnsubscribeMethod::Browser { .. }
        ));
    }
    for url in ["https://banco.com@malo.com/", "https://@malo.com/"] {
        assert_eq!(
            web.unsubscribe_method(&headers(&format!("<{url}>"), Some(POST), true)),
            UnsubscribeMethod::None
        );
    }
}

#[tokio::test]
async fn blocks_private_addresses() {
    let web = WebClient::new().unwrap();
    let public = "8.8.8.8:443".parse().unwrap();
    for address in [
        "0.0.0.0",
        "127.0.0.1",
        "10.0.0.1",
        "172.31.0.1",
        "192.168.0.1",
        "169.254.169.254",
        "100.64.0.1",
        "224.0.0.1",
        "240.0.0.1",
        "198.18.0.1",
        "192.0.2.1",
        "::",
        "::1",
        "fe80::1",
        "fc00::1",
        "ff02::1",
        "2001:db8::1",
        "::ffff:8.8.8.8",
        "::127.0.0.1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::",
    ] {
        let ip: IpAddr = address.parse().unwrap();
        assert!(!public_ip(ip), "{ip}");
        assert_eq!(
            validate_addresses(&[public, (ip, 443).into()]).unwrap_err().code,
            ErrorCode::BlockedUrl
        );
        let url = format!("https://{}/", std::net::SocketAddr::from((ip, 443)));
        assert_eq!(web.one_click_unsubscribe(&url).await.unwrap_err().code, ErrorCode::BlockedUrl);
    }
    let mixed_dns = WebClient::for_test("127.0.0.1:1".parse().unwrap(), move |_| {
        vec![public, "127.0.0.1:443".parse().unwrap()]
    });
    assert_eq!(mixed_dns.one_click_unsubscribe(URL).await.unwrap_err().code, ErrorCode::BlockedUrl);
    assert!(public_ip("2606:4700::1111".parse().unwrap()));
    assert_eq!(validate_addresses(&[]).unwrap_err().code, ErrorCode::BlockedUrl);
    for url in ["http://unsub.invalid/", "https://unsub.invalid:444/", "https://2130706433/"] {
        assert_eq!(web.fetch_image(url).await.unwrap_err().code, ErrorCode::BlockedUrl);
    }
}

async fn server(responses: Vec<Vec<u8>>) -> (WebClient, Arc<AtomicUsize>, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let tls = ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(include_bytes!("fixtures/server.der").to_vec())],
        PrivatePkcs8KeyDer::from(include_bytes!("fixtures/server-key.der").to_vec()).into(),
    )
    .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(tls));
    let requests = tokio::spawn(async move {
        let mut requests = Vec::new();
        for response in responses {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = acceptor.accept(stream).await.unwrap();
            let mut request = Vec::new();
            loop {
                request.push(stream.read_u8().await.unwrap());
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            if request.starts_with(b"POST ") {
                let mut body = vec![0; POST.len()];
                stream.read_exact(&mut body).await.unwrap();
                request.extend(body);
            }
            requests.push(String::from_utf8(request).unwrap());
            stream.write_all(&response).await.unwrap();
            let _ = stream.shutdown().await;
        }
        requests
    });
    let lookups = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&lookups);
    let web = WebClient::for_test(address, move |host| {
        assert_eq!(host, "unsub.invalid");
        counter.fetch_add(1, Ordering::SeqCst);
        vec![address]
    });
    (web, lookups, requests)
}

#[tokio::test]
async fn sends_exact_request() {
    let (web, _, requests) = server(vec![b"HTTP/1.1 204 No Content\r\n\r\n".to_vec()]).await;
    web.one_click_unsubscribe(URL).await.unwrap();
    let requests = requests.await.unwrap();
    let (head, body) = requests[0].split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /leave HTTP/1.1\r\n"));
    assert!(head.contains("\r\ncontent-type: application/x-www-form-urlencoded"));
    assert!(head.contains("\r\nuser-agent: Altrbox"));
    assert!(head.contains("\r\nhost: unsub.invalid"));
    assert!(!head.contains("\r\ncookie:"));
    assert!(!head.contains("\r\nreferer:"));
    assert_eq!(body, POST);
}

#[tokio::test]
async fn connects_to_the_checked_ip() {
    let (web, lookups, requests) = server(vec![b"HTTP/1.1 204 No Content\r\n\r\n".to_vec()]).await;
    web.one_click_unsubscribe(URL).await.unwrap();
    assert_eq!(lookups.load(Ordering::SeqCst), 1);
    assert_eq!(requests.await.unwrap().len(), 1);
}

fn redirect(location: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}

#[tokio::test]
async fn redirects() {
    let (web, _, _) = server(vec![redirect("/image")]).await;
    assert_eq!(web.one_click_unsubscribe(URL).await.unwrap_err().code, ErrorCode::BlockedUrl);
    for location in [
        "https://127.0.0.1/image",
        "http://unsub.invalid/image",
        "//@unsub.invalid/image",
        "https://unsub.invalid:444/image",
    ] {
        let (web, lookups, _) = server(vec![redirect(location)]).await;
        assert_eq!(web.fetch_image(URL).await.unwrap_err().code, ErrorCode::BlockedUrl);
        assert_eq!(lookups.load(Ordering::SeqCst), 1);
    }
    let mut responses = vec![redirect("/image"); 3];
    responses.push(
        b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 3\r\n\r\nabc".to_vec(),
    );
    let (web, lookups, _) = server(responses).await;
    let image = web.fetch_image(URL).await.unwrap();
    assert_eq!(image.url, URL);
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.bytes, b"abc");
    assert_eq!(lookups.load(Ordering::SeqCst), 4);
    let (web, lookups, _) = server(vec![redirect("/image"); 4]).await;
    assert_eq!(web.fetch_image(URL).await.unwrap_err().code, ErrorCode::BlockedUrl);
    assert_eq!(lookups.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn image_type_and_stream_limit() {
    for mime in ["text/html", "IMAGE/SVG+XML; charset=utf-8", "image/svg"] {
        let (web, _, _) = server(vec![
            format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: 0\r\n\r\n")
                .into_bytes(),
        ])
        .await;
        assert_eq!(web.fetch_image(URL).await.unwrap_err().code, ErrorCode::InvalidInput);
    }
    for size in [5_000_000, 5_000_001] {
        let mut response = format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nTransfer-Encoding: chunked\r\n\r\n{size:x}\r\n").into_bytes();
        response.extend(std::iter::repeat_n(b'a', size));
        response.extend(b"\r\n0\r\n\r\n");
        let (web, _, _) = server(vec![response]).await;
        let result = web.fetch_image(URL).await;
        if size == 5_000_000 {
            assert_eq!(result.unwrap().bytes.len(), size);
        } else {
            assert_eq!(result.unwrap_err().code, ErrorCode::InvalidInput);
        }
    }
}
