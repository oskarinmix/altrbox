//! Conector IMAP, SQLite, limpiador de HTML y motor reales contra un Gmail simulado.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use grust_core::{fakes::*, store_contract::*, *};
use grust_engine::{Deps, Engine, EngineConfig};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

const SHOP: &str = "ofertas@tienda.test";
const BANK: &str = "avisos@banco.test";

struct Mail {
    from: &'static str,
    subject: String,
    labels: &'static str,
    flags: Vec<&'static str>,
}

struct Gmail {
    uid_validity: u32,
    mails: BTreeMap<u32, Mail>,
    trash: Vec<u32>,
    unexpected: Vec<String>,
    /// Corta la conexión después de atender tantas órdenes `UID FETCH`.
    cut_after_fetches: Option<u32>,
    /// Mueve los correos y corta sin responder.
    cut_during_move: bool,
}

type Shared = Arc<Mutex<Gmail>>;

fn gmail(count: u32) -> Shared {
    let mails = (1..=count)
        .map(|uid| {
            let from = if uid % 4 == 0 { BANK } else { SHOP };
            let mail = Mail {
                from,
                subject: format!("Aviso {uid}"),
                labels: r#""\\Inbox""#,
                flags: vec![],
            };
            (uid, mail)
        })
        .collect();
    Arc::new(Mutex::new(Gmail {
        uid_validity: 7,
        mails,
        trash: vec![],
        unexpected: vec![],
        cut_after_fetches: None,
        cut_during_move: false,
    }))
}

fn uids(set: &str) -> Vec<u32> {
    set.split(',')
        .flat_map(|part| {
            let (first, last) = part.split_once(':').unwrap_or((part, part));
            first.parse::<u32>().unwrap()..=last.parse().unwrap()
        })
        .collect()
}

fn fetch(uid: u32, mail: &Mail, items: &str) -> String {
    let flags = mail.flags.join(" ");
    if items == "(UID BODY.PEEK[])" {
        let raw = format!(
            "From: {}\r\nSubject: {}\r\nContent-Type: text/html\r\n\r\n<p>Hola {uid}</p><script>x</script>\r\n",
            mail.from, mail.subject
        );
        return format!("* {uid} FETCH (UID {uid} BODY[] {{{}}}\r\n{raw})\r\n", raw.len());
    }
    if items == "(UID X-GM-LABELS FLAGS)" {
        return format!(
            "* {uid} FETCH (UID {uid} X-GM-LABELS ({}) FLAGS ({flags}))\r\n",
            mail.labels
        );
    }
    let headers = format!("From: Remitente <{}>\r\nSubject: {}\r\n\r\n", mail.from, mail.subject);
    format!(
        "* {uid} FETCH (UID {uid} X-GM-MSGID {} X-GM-LABELS ({}) FLAGS ({flags}) INTERNALDATE \"01-Jan-2026 00:00:00 +0000\" RFC822.SIZE 1000 BODY[HEADER.FIELDS (FROM SUBJECT)] {{{}}}\r\n{headers})\r\n",
        9_000_000_000_000_000_000 + u64::from(uid),
        mail.labels,
        headers.len()
    )
}

/// Devuelve la respuesta, o `None` para cortar la conexión.
fn answer(state: &Shared, command: &str) -> Option<String> {
    let mut state = state.lock().unwrap();
    let words: Vec<_> = command.splitn(5, ' ').collect();
    match words[..] {
        ["LOGIN", _, "\"clave\""] => Some(String::new()),
        ["CAPABILITY"] => Some("* CAPABILITY IMAP4rev1 MOVE X-GM-EXT-1\r\n".into()),
        ["LIST", ..] => Some(
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
             * LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Todos\"\r\n\
             * LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Papelera\"\r\n"
                .into(),
        ),
        ["SELECT", "\"[Gmail]/Todos\""] => Some(format!(
            "* {} EXISTS\r\n* OK [UIDVALIDITY {}] .\r\n* OK [UIDNEXT {}] .\r\n",
            state.mails.len(),
            state.uid_validity,
            state.mails.keys().last().map_or(1, |uid| uid + 1)
        )),
        ["UID", "SEARCH", "UID", set] => {
            let (first, last) = set.split_once(':').unwrap();
            let range = first.parse::<u32>().unwrap()..=last.parse().unwrap();
            let found: Vec<_> = state.mails.range(range).map(|(uid, _)| uid.to_string()).collect();
            Some(format!("* SEARCH {}\r\n", found.join(" ")))
        }
        ["UID", "FETCH", set, ..] => {
            if let Some(left) = &mut state.cut_after_fetches {
                if *left == 0 {
                    state.cut_after_fetches = None;
                    return None;
                }
                *left -= 1;
            }
            let items = &command["UID FETCH ".len() + set.len() + 1..];
            let mails = &state.mails;
            Some(
                uids(set)
                    .into_iter()
                    .filter_map(|uid| Some(fetch(uid, mails.get(&uid)?, items)))
                    .collect(),
            )
        }
        ["UID", "STORE", uid, "+FLAGS.SILENT", "(\\Seen)"] => {
            state.mails.get_mut(&uid.parse().unwrap()).unwrap().flags.push("\\Seen");
            Some(String::new())
        }
        ["UID", "MOVE", set, "\"[Gmail]/Papelera\""] => {
            let mut reply = String::new();
            for uid in uids(set) {
                if state.mails.remove(&uid).is_some() {
                    state.trash.push(uid);
                    reply.push_str("* 1 EXPUNGE\r\n");
                }
            }
            (!std::mem::take(&mut state.cut_during_move)).then_some(reply)
        }
        _ => {
            state.unexpected.push(words[..words.len().min(2)].join(" "));
            None
        }
    }
}

async fn serve(state: Shared, stream: DuplexStream) {
    let mut stream = BufReader::new(stream);
    let _ = stream.write_all(b"* OK Gimap ready\r\n").await;
    let mut line = String::new();
    while matches!(stream.read_line(&mut line).await, Ok(size) if size > 0) {
        let (tag, command) = line.trim_end().split_once(' ').unwrap();
        let Some(mut reply) = answer(&state, command) else { return };
        reply.push_str(&format!("{tag} OK Success\r\n"));
        if stream.write_all(reply.as_bytes()).await.is_err() {
            return;
        }
        line.clear();
    }
}

struct Server(BTreeMap<&'static str, Shared>);

#[async_trait::async_trait]
impl MailConnector for Server {
    async fn connect(&self, credentials: &Credentials) -> Result<Box<dyn MailSession>> {
        let state = self.0[credentials.email.as_str()].clone();
        let (client, server) = tokio::io::duplex(64 * 1024);
        tokio::spawn(serve(state, server));
        grust_mail::login_over(client, credentials).await
    }
}

async fn start(
    folder: &Path,
    accounts: &[(&'static str, &Shared)],
    secrets: &Arc<FakeSecrets>,
) -> Engine {
    Engine::start(
        Deps {
            store: Arc::new(grust_store::SqliteStore::open(&folder.join("grust.db")).unwrap()),
            mail: Arc::new(Server(accounts.iter().map(|(e, s)| (*e, (*s).clone())).collect())),
            secrets: secrets.clone(),
            renderer: Arc::new(grust_content::HtmlRenderer::new()),
            web: Arc::new(FakeWeb::default()),
            clock: Arc::new(FakeClock::default()),
        },
        EngineConfig {
            undo: Duration::from_millis(300),
            retry_base: Duration::from_millis(20),
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

type Events = tokio::sync::broadcast::Receiver<EngineEvent>;

async fn until(events: &mut Events, mut done: impl FnMut(&EngineEvent) -> bool) {
    tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            match events.recv().await {
                Ok(event) if done(&event) => return,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(error) => panic!("{error}"),
            }
        }
    })
    .await
    .expect("el motor no terminó a tiempo");
}

async fn synced(events: &mut Events) {
    until(events, |e| matches!(e, EngineEvent::SyncProgress { finished: true, .. })).await;
}

async fn operation_done(events: &mut Events) {
    until(events, |e| {
        matches!(e, EngineEvent::OperationChanged { operation } if operation.state == OperationState::Done)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_from_scan_to_trash() {
    let (one, two) = (gmail(1200), gmail(40));
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FakeSecrets::default());
    let accounts = [("uno@example.test", &one), ("dos@example.test", &two)];
    // Un corte en mitad del primer análisis.
    one.lock().unwrap().cut_after_fetches = Some(1);
    let engine = start(folder.path(), &accounts, &secrets).await;
    let mut events = engine.subscribe();
    let first = engine.add_account("uno@example.test", Secret::new("cla ve")).await.unwrap();
    synced(&mut events).await;
    engine.add_account("dos@example.test", Secret::new("clave")).await.unwrap();
    synced(&mut events).await;

    let page = engine.list_senders(senders(GroupBy::Address)).await.unwrap();
    let counts: Vec<_> = page.groups.iter().map(|g| (g.key.as_str(), g.count)).collect();
    assert_eq!(counts, [(SHOP, 930), (BANK, 310)]);

    // Solo la primera cuenta, conservando los tres más nuevos.
    let mut selection = trash(&[SHOP], TrashScope::KeepLatest { count: 3 });
    selection.account_ids = Some(vec![first.id]);

    let undone = engine.preview_trash(selection.clone()).await.unwrap();
    let operation = engine.confirm_trash(&undone.preview_id, false).await.unwrap();
    engine.undo_operation(operation.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(one.lock().unwrap().trash.is_empty());

    let preview = engine.preview_trash(selection).await.unwrap();
    assert_eq!(preview.total, 897);
    // Llega un correo nuevo y se corta la conexión justo después del primer MOVE.
    {
        let mut state = one.lock().unwrap();
        state.cut_during_move = true;
        let mail =
            Mail { from: SHOP, subject: "Nuevo".into(), labels: r#""\\Inbox""#, flags: vec![] };
        state.mails.insert(5000, mail);
    }
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    operation_done(&mut events).await;
    {
        let state = one.lock().unwrap();
        let mut moved = state.trash.clone();
        moved.sort_unstable();
        let expected: Vec<_> = (1..=1200).filter(|uid| uid % 4 != 0).take(897).collect();
        assert!(moved == expected, "se movieron otros correos");
        assert!(state.mails.contains_key(&5000));
    }
    assert!(two.lock().unwrap().trash.is_empty());

    // Lectura: se limpia el HTML y se marca como leído en Gmail.
    let messages = engine
        .list_messages(MessageQuery {
            account_ids: None,
            group_by: GroupBy::Address,
            key: Some(BANK.into()),
            inbox_only: false,
            since: None,
            search: None,
            offset: 0,
            limit: 1,
        })
        .await
        .unwrap();
    let opened = engine.open_message(messages.messages[0].id).await.unwrap();
    assert!(opened.content.html.contains("Hola") && !opened.content.html.contains("script"));
    let seen = [&one, &two]
        .iter()
        .flat_map(|s| s.lock().unwrap().mails.values().map(|m| m.flags.len()).collect::<Vec<_>>())
        .sum::<usize>();
    assert_eq!(seen, 1);

    engine.shutdown().await;
    assert_eq!(one.lock().unwrap().unexpected, Vec::<String>::new());
    assert_eq!(two.lock().unwrap().unexpected, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_keeps_progress_and_asks_about_waiting_operations() {
    let mailbox = gmail(1000);
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FakeSecrets::default());
    let accounts = [("uno@example.test", &mailbox)];
    let engine = start(folder.path(), &accounts, &secrets).await;
    let mut events = engine.subscribe();
    engine.add_account("uno@example.test", Secret::new("clave")).await.unwrap();
    synced(&mut events).await;
    let preview = engine.preview_trash(trash(&[BANK], TrashScope::All)).await.unwrap();
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    engine.shutdown().await;
    drop(engine);

    let engine = start(folder.path(), &accounts, &secrets).await;
    let mut events = engine.subscribe();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let operations = engine.list_operations().await.unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].state, OperationState::Paused);
    assert!(mailbox.lock().unwrap().trash.is_empty());
    engine.resume_operation(operations[0].id).await.unwrap();
    operation_done(&mut events).await;
    assert_eq!(mailbox.lock().unwrap().trash.len(), 250);
    engine.shutdown().await;
}

/// Mide solo el trabajo local. El tiempo real depende de Gmail.
#[tokio::test(flavor = "multi_thread")]
async fn scans_a_large_mailbox() {
    let mailbox = gmail(50_000);
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FakeSecrets::default());
    let engine = start(folder.path(), &[("uno@example.test", &mailbox)], &secrets).await;
    let mut events = engine.subscribe();
    let begin = Instant::now();
    engine.add_account("uno@example.test", Secret::new("clave")).await.unwrap();
    synced(&mut events).await;
    println!("50.000 correos en {:?}", begin.elapsed());
    let begin = Instant::now();
    let page = engine.list_senders(senders(GroupBy::Address)).await.unwrap();
    println!("lista de remitentes en {:?}", begin.elapsed());
    assert_eq!(page.total_messages, 50_000);
    engine.shutdown().await;
}
