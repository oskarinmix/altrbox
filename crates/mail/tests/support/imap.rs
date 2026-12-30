use super::{connect::login, parse::parse_headers};
use altrbox_core::{error::ErrorCode, ports::MailSession, types::*};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

fn script(steps: Vec<(&'static str, String)>) -> (DuplexStream, tokio::task::JoinHandle<()>) {
    let (client, server) = tokio::io::duplex(8192);
    let task = tokio::spawn(async move {
        let mut server = BufReader::new(server);
        server.write_all(b"* OK Gmail de prueba\r\n").await.unwrap();
        for (expected, response) in steps {
            let mut line = String::new();
            server.read_line(&mut line).await.unwrap();
            let (tag, command) = line.trim_end().split_once(' ').unwrap();
            assert_eq!(command, expected);
            server.write_all(response.replace("{tag}", tag).as_bytes()).await.unwrap();
        }
        let mut extra = String::new();
        assert_eq!(server.read_line(&mut extra).await.unwrap(), 0);
    });
    (client, task)
}

const LOGIN: &str = r#"LOGIN "prueba" "a\"b\\c""#;
const ALL: &str = "[Gmail]/T&APM-dos";
const SELECT: &str = "* 2 EXISTS\r\n* OK [UIDVALIDITY 42] válido\r\n* OK [UIDNEXT 8] siguiente\r\n{tag} OK seleccionado\r\n";

async fn session(
    moves: bool,
    steps: &[(&'static str, &str)],
) -> (impl MailSession + use<>, tokio::task::JoinHandle<()>) {
    let mut commands = vec![
        (LOGIN, "{tag} OK conectado\r\n".into()),
        (
            "CAPABILITY",
            format!(
                "* CAPABILITY IMAP4rev1 {}\r\n{{tag}} OK capacidades\r\n",
                if moves { "MOVE" } else { "X-GM-EXT-1" }
            ),
        ),
    ];
    commands.extend(steps.iter().map(|(cmd, reply)| (*cmd, (*reply).into())));
    let (stream, task) = script(commands);
    (login(stream, "prueba", r#"a"b\c"#).await.unwrap(), task)
}

#[tokio::test]
async fn login_failure_is_auth_failed() {
    for (reply, code) in [
        ("{tag} NO [AUTHENTICATIONFAILED] rechazado\r\n", ErrorCode::AuthFailed),
        ("{tag} NO Too many simultaneous connections\r\n", ErrorCode::RateLimited),
        ("{tag} NO [THROTTLED] espere\r\n", ErrorCode::RateLimited),
        ("{tag} NO [OVERQUOTA] espere\r\n", ErrorCode::RateLimited),
        ("", ErrorCode::Network),
    ] {
        let (stream, task) = if reply.is_empty() {
            let (client, server) = tokio::io::duplex(64);
            drop(server);
            (client, None)
        } else {
            let (stream, task) = script(vec![(LOGIN, reply.into())]);
            (stream, Some(task))
        };
        assert_eq!(login(stream, "prueba", r#"a"b\c"#).await.err().unwrap().code, code);
        if let Some(task) = task {
            task.await.unwrap();
        }
    }
}

#[tokio::test]
async fn finds_folders_by_attribute() {
    let (mut mail, mail_task) = session(true, &[(
        r#"LIST "" "*""#,
        "* LIST (\\All) \"/\" \"[Gmail]/T&APM-dos\"\r\n* LIST (\\Trash) \"/\" \"[Gmail]/Corbeille\"\r\n{tag} OK carpetas\r\n",
    )]).await;
    assert_eq!(
        mail.folders().await.unwrap(),
        MailFolders { all_mail: ALL.into(), trash: "[Gmail]/Corbeille".into() }
    );
    let (mut missing, missing_task) =
        session(true, &[(r#"LIST "" "*""#, "{tag} OK carpetas\r\n")]).await;
    assert_eq!(missing.folders().await.unwrap_err().code, ErrorCode::AllMailHidden);
    drop(mail);
    mail_task.await.unwrap();
    drop(missing);
    missing_task.await.unwrap();
}

#[tokio::test]
async fn list_uids_handles_empty_range() {
    let (mut mail, mail_task) = session(
        true,
        &[
            (r#"SELECT "[Gmail]/T&APM-dos""#, SELECT),
            ("UID SEARCH UID 3:7", "* SEARCH 9 7 2 3\r\n{tag} OK búsqueda\r\n"),
        ],
    )
    .await;
    assert_eq!(
        mail.open_all_mail(ALL).await.unwrap(),
        MailboxStatus { uid_validity: 42, uid_next: 8, exists: 2 }
    );
    assert!(mail.list_uids(8, 7).await.unwrap().is_empty());
    assert_eq!(mail.list_uids(3, 7).await.unwrap(), vec![3, 7]);
    drop(mail);
    mail_task.await.unwrap();
}

#[tokio::test]
async fn trash_uses_only_move_and_uid_sets_are_compact() {
    let (mut mail, mail_task) =
        session(true, &[(r#"UID MOVE 1:3,7 "Corbeille""#, "{tag} OK movido\r\n")]).await;
    mail.move_to_trash(&[], "Corbeille").await.unwrap();
    mail.move_to_trash(&[7, 3, 2, 1, 1], "Corbeille").await.unwrap();
    let (mut unsupported, unsupported_task) = session(false, &[]).await;
    assert_eq!(
        unsupported.move_to_trash(&[1], "Corbeille").await.unwrap_err().code,
        ErrorCode::Unsupported
    );
    drop(mail);
    mail_task.await.unwrap();
    drop(unsupported);
    unsupported_task.await.unwrap();
}

#[tokio::test]
async fn reading_never_marks_seen() {
    let (mut mail, mail_task) = session(
        true,
        &[
            (
                "UID FETCH 7 (UID BODY.PEEK[])",
                "* 1 FETCH (UID 7 BODY[] {4}\r\ntest)\r\n{tag} OK leído\r\n",
            ),
            ("UID STORE 7 +FLAGS.SILENT (\\Seen)", "{tag} OK marcado\r\n"),
            ("UID STORE 1:3,7 -FLAGS.SILENT (\\Seen)", "{tag} OK marcado\r\n"),
        ],
    )
    .await;
    assert_eq!(mail.fetch_raw(7).await.unwrap(), b"test");
    mail.set_seen(&[7], true).await.unwrap();
    mail.set_seen(&[], false).await.unwrap();
    mail.set_seen(&[7, 3, 2, 1], false).await.unwrap();
    drop(mail);
    mail_task.await.unwrap();
}

#[test]
fn decodes_names_and_subjects() {
    let headers = parse_headers(b"From: =?ISO-8859-1?Q?Andr=E9?= <a@example.test>\r\nSubject: =?UTF-8?Q?C=C3=B3digo?=\r\n\r\n");
    assert_eq!(headers.name.as_deref(), Some("André"));
    assert_eq!(headers.subject, "Código");
    let headers = parse_headers(b"Subject: Hola \xff\r\n\r\n");
    assert!(headers.subject.starts_with("Hola"));
    assert_eq!(headers.address, "");
}

#[test]
fn dkim_only_from_google() {
    for (results, expected) in [
        ("mx.google.com; dkim=pass header.i=@example.test", true),
        (
            "example.test; dkim=pass\r\nAuthentication-Results: mx.google.com; dkim=fail\r\nAuthentication-Results: mx.google.com; dkim=pass",
            false,
        ),
        ("mx.google.com.example.test; dkim=pass", false),
        ("mx.google.com; spf=pass (texto; dkim=pass); dkim=fail", false),
    ] {
        let raw = format!(
            "Authentication-Results: {results}\r\nList-Unsubscribe: <https://example.test>\r\n\r\n"
        );
        assert_eq!(parse_headers(raw.as_bytes()).unsubscribe.unwrap().dkim_pass, expected);
    }
}

#[tokio::test]
async fn fetch_headers_reads_everything() {
    const FIELDS: &str =
        "FROM SUBJECT DATE LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST LIST-ID AUTHENTICATION-RESULTS";
    let headers = concat!(
        "From: Equipo <equipo@example.test>\r\nSubject: Boletín\r\n",
        "Date: Sun, 27 Dec 2026 11:00:00 +0000\r\nList-Id: Lista <lista.example.test>\r\n",
        "List-Unsubscribe: <https://example.test/baja>,\r\n <mailto:baja@example.test>\r\n",
        "List-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n",
        "Authentication-Results: mx.google.com; dkim=pass\r\n\r\n",
    );
    let mut reply = String::new();
    // Gmail manda las etiquetas del sistema entre comillas y con la barra doble.
    for (uid, labels) in
        [(1, r#""\\Inbox" "\\Sent" "Mis \"cosas\"""#), (2, r#""\\Sent" Inbox"#), (3, r"\Draft")]
    {
        reply.push_str(&format!(
            "* {uid} FETCH (UID {uid} X-GM-MSGID 90000000000000000{uid} X-GM-LABELS ({labels}) FLAGS (\\Seen \\Flagged) INTERNALDATE \" 1-Jan-1970 02:00:00 +0200\" RFC822.SIZE 345 BODY[HEADER.FIELDS ({FIELDS})] {{{}}}\r\n{headers})\r\n",
            headers.len(),
        ));
    }
    reply.push_str("{tag} OK cabeceras\r\n");
    let (mut mail, mail_task) = session(true, &[
        ("UID FETCH 1:4 (UID X-GM-MSGID X-GM-LABELS FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST LIST-ID AUTHENTICATION-RESULTS)])", &reply),
        ("UID FETCH 1 (UID X-GM-LABELS FLAGS)", "* 1 FETCH (UID 1 FLAGS (\\Flagged) X-GM-LABELS (\"\\\\Inbox\"))\r\n{tag} OK indicadores\r\n"),
    ]).await;
    let messages = mail.fetch_headers(&[1, 2, 3, 4]).await.unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(
        messages[0],
        RemoteMessage {
            uid: 1,
            gmail_id: 900000000000000001,
            from_name: Some("Equipo".into()),
            from_address: "equipo@example.test".into(),
            subject: "Boletín".into(),
            date: 0,
            size: 345,
            seen: true,
            flagged: true,
            in_inbox: true,
            outgoing: false,
            unsubscribe: Some(UnsubscribeHeaders {
                list_unsubscribe: "<https://example.test/baja>, <mailto:baja@example.test>".into(),
                list_unsubscribe_post: Some("List-Unsubscribe=One-Click".into()),
                dkim_pass: true,
            }),
        }
    );
    assert!(messages[1..].iter().all(|message| message.outgoing && !message.in_inbox));
    assert_eq!(
        mail.fetch_flags(&[1]).await.unwrap(),
        vec![RemoteFlags { uid: 1, seen: false, flagged: true, in_inbox: true, outgoing: false },]
    );
    drop(mail);
    mail_task.await.unwrap();
}

#[tokio::test]
async fn damaged_message_does_not_block_the_batch() {
    let date = "Date: Thu, 1 Jan 1970 00:01:00 +0000\r\n\r\n";
    let section = "BODY[HEADER.FIELDS (FROM)]";
    let start = "X-GM-LABELS () FLAGS () RFC822.SIZE 9 INTERNALDATE";
    let reply = format!(
        "* 1 FETCH (UID 1 X-GM-MSGID 1 {start} \"dañada\" {section} {{{}}}\r\n{date})\r\n\
         * 2 FETCH (UID 2 X-GM-MSGID 2 {start} \"dañada\" {section} NIL)\r\n\
         * 3 FETCH (UID 3 X-GM-MSGID 3 {start} \" 1-Jan-1970 00:02:00 +0000\" {section} NIL)\r\n\
         {{tag}} OK cabeceras\r\n",
        date.len(),
    );
    let (mut mail, mail_task) = session(true, &[
        ("UID FETCH 1:3 (UID X-GM-MSGID X-GM-LABELS FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST LIST-ID AUTHENTICATION-RESULTS)])", &reply),
    ]).await;
    let dates: Vec<_> =
        mail.fetch_headers(&[1, 2, 3]).await.unwrap().iter().map(|mail| mail.date).collect();
    assert_eq!(dates, [60, 0, 120]);
    drop(mail);
    mail_task.await.unwrap();
}

#[tokio::test]
async fn rejected_commands_propagate_errors() {
    let (mut mail, mail_task) = session(
        true,
        &[
            ("UID SEARCH UID 1:7", "{tag} NO [THROTTLED] espere\r\n"),
            ("UID FETCH 7 (UID BODY.PEEK[])", "{tag} NO [OVERQUOTA] espere\r\n"),
            ("UID STORE 7 +FLAGS.SILENT (\\Seen)", "{tag} NO rechazado\r\n"),
        ],
    )
    .await;
    assert_eq!(mail.list_uids(1, 7).await.unwrap_err().code, ErrorCode::RateLimited);
    assert_eq!(mail.fetch_raw(7).await.unwrap_err().code, ErrorCode::RateLimited);
    assert_eq!(mail.set_seen(&[7], true).await.unwrap_err().code, ErrorCode::Network);
    drop(mail);
    mail_task.await.unwrap();
}

#[tokio::test]
async fn timeout_is_network() {
    use std::{future::pending, time::Duration};
    let err = super::connect::timed::<()>(Duration::ZERO, pending()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Network);
}

#[test]
fn builds_tls_with_platform_verifier() {
    assert!(super::connect::tls_config().is_ok());
}

#[tokio::test]
async fn labels_are_listed_created_and_added_without_system_names() {
    let list = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
                * LIST (\\Noselect) \"/\" \"[Gmail]\"\r\n\
                * LIST (\\Trash) \"/\" \"[Gmail]/Trash\"\r\n\
                * LIST (\\Noselect) \"/\" \"Padre\"\r\n\
                * LIST () \"/\" \"Padre/A&APE-o\"\r\n\
                * LIST () \"/\" \"Mi \\\"banco\\\"\"\r\n{tag} OK carpetas\r\n";
    let (mut mail, task) = session(
        true,
        &[
            (r#"LIST "" "*""#, list),
            (r#"CREATE "A&APE-o &- m&AOE-s""#, "{tag} OK creada\r\n"),
            (r#"CREATE "Otra""#, "{tag} NO [CANNOT] nombre reservado\r\n"),
            (
                r#"UID STORE 1:2,9 +X-GM-LABELS ("Mi \"banco\"")"#,
                "* 1 FETCH (UID 1 X-GM-LABELS (\"Mi \\\"banco\\\"\"))\r\n{tag} OK etiquetado\r\n",
            ),
        ],
    )
    .await;
    assert_eq!(mail.labels().await.unwrap(), ["Padre/Año", "Mi \"banco\""]);
    mail.create_label("Año & más").await.unwrap();
    assert_eq!(mail.create_label("Otra").await.unwrap_err().code, ErrorCode::InvalidInput);
    mail.add_label(&[9, 2, 1], "Mi \"banco\"").await.unwrap();
    mail.add_label(&[], "Zelle").await.unwrap();
    // Ninguna orden llega a Gmail con un nombre de sistema.
    for bad in ["\\Trash", "\\Deleted", "Trash", "[Gmail]/Trash"] {
        assert_eq!(mail.create_label(bad).await.unwrap_err().code, ErrorCode::InvalidInput);
        assert_eq!(mail.add_label(&[1], bad).await.unwrap_err().code, ErrorCode::InvalidInput);
    }
    drop(mail);
    task.await.unwrap();
}

#[tokio::test]
async fn categories_come_from_gmail_search_and_a_refusal_is_not_a_network_error() {
    let (mut mail, task) = session(
        true,
        &[
            ("UID SEARCH UID 2:9 X-GM-RAW \"category:updates\"", "* SEARCH 3\r\n{tag} OK .\r\n"),
            ("UID SEARCH UID 2:9 X-GM-RAW \"category:forums\"", "* SEARCH\r\n{tag} OK .\r\n"),
            ("UID SEARCH UID 2:9 X-GM-RAW \"category:social\"", "* SEARCH 4\r\n{tag} OK .\r\n"),
            (
                "UID SEARCH UID 2:9 X-GM-RAW \"category:promotions\"",
                "* SEARCH 3 5 6 12\r\n{tag} OK .\r\n",
            ),
            ("UID SEARCH UID 1:9 X-GM-RAW \"category:updates\"", "{tag} BAD desconocido\r\n"),
            ("UID SEARCH UID 1:9 X-GM-RAW \"category:updates\"", "{tag} NO [THROTTLED] .\r\n"),
        ],
    )
    .await;
    let found = mail.categories(2, 9).await.unwrap();
    let expected = [
        (3, Category::Updates),
        (4, Category::Social),
        (5, Category::Promotions),
        (6, Category::Promotions),
    ];
    assert_eq!(found, expected.into());
    assert!(mail.categories(9, 2).await.unwrap().is_empty());
    assert_eq!(mail.categories(1, 9).await.unwrap_err().code, ErrorCode::Unsupported);
    assert_eq!(mail.categories(1, 9).await.unwrap_err().code, ErrorCode::RateLimited);
    drop(mail);
    task.await.unwrap();
}

#[tokio::test]
async fn archives_and_restores_inbox_label() {
    let (mut mail, task) = session(
        true,
        &[
            (r"UID STORE 1:3,7 -X-GM-LABELS (\Inbox)", "{tag} OK archivado\r\n"),
            (r"UID STORE 7 +X-GM-LABELS (\Inbox)", "{tag} OK restaurado\r\n"),
        ],
    )
    .await;
    mail.set_in_inbox(&[], false).await.unwrap();
    mail.set_in_inbox(&[7, 3, 2, 1], false).await.unwrap();
    mail.set_in_inbox(&[7], true).await.unwrap();
    drop(mail);
    task.await.unwrap();
}
