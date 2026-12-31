//! Real IMAP connector, SQLite, HTML sanitizer and engine against a simulated Gmail.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use altrbox_core::{fakes::*, store_contract::*, *};
use altrbox_engine::{Deps, Engine, EngineConfig};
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
    created: Vec<String>,
    labeled: BTreeMap<u32, String>,
    /// Drops the connection after serving this many `UID FETCH` commands.
    cut_after_fetches: Option<u32>,
    /// Moves the messages and disconnects without replying.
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
        created: vec![],
        labeled: BTreeMap::new(),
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

/// Returns the reply, or `None` to drop the connection.
fn answer(state: &Shared, command: &str) -> Option<String> {
    let mut state = state.lock().unwrap();
    let words: Vec<_> = command.splitn(5, ' ').collect();
    match words[..] {
        ["LOGIN", _, "\"clave\""] => Some(String::new()),
        ["CAPABILITY"] => Some("* CAPABILITY IMAP4rev1 MOVE X-GM-EXT-1\r\n".into()),
        ["LIST", ..] => Some(
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
             * LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Todos\"\r\n\
             * LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Papelera\"\r\n\
             * LIST (\\HasNoChildren) \"/\" \"Env&AO0-os\"\r\n"
                .into(),
        ),
        ["CREATE", ..] => {
            state.created.push(command["CREATE ".len()..].into());
            Some(String::new())
        }
        [
            "UID",
            "STORE",
            set,
            action @ ("+X-GM-LABELS" | "-X-GM-LABELS"),
            r"(\Inbox)" | r#"("\\Inbox")"#,
        ] => {
            let mut answer = String::new();
            for uid in uids(set) {
                let mail = state.mails.get_mut(&uid).unwrap();
                mail.labels = if action == "+X-GM-LABELS" { r#""\\Inbox""# } else { "" };
                answer.push_str(&format!(
                    "* {uid} FETCH (UID {uid} X-GM-LABELS ({}))\r\n",
                    mail.labels
                ));
            }
            Some(answer)
        }
        ["UID", "STORE", set, "+X-GM-LABELS", label] => {
            state.labeled.extend(uids(set).into_iter().map(|uid| (uid, label.to_owned())));
            let changed = uids(set).into_iter();
            Some(
                changed
                    .map(|uid| format!("* {uid} FETCH (UID {uid} X-GM-LABELS ())\r\n"))
                    .collect(),
            )
        }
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
        ["UID", "SEARCH", "UID", set, query] => {
            // Here the promotions are the shop messages ending in 1.
            let (first, last) = set.split_once(':').unwrap();
            let range = first.parse::<u32>().unwrap()..=last.parse().unwrap();
            let found = state.mails.range(range).filter(|(uid, mail)| {
                query == r#"X-GM-RAW "category:promotions""# && mail.from == SHOP && *uid % 10 == 1
            });
            let found: Vec<_> = found.map(|(uid, _)| uid.to_string()).collect();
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
        ["UID", "STORE", set, sign @ ("+FLAGS.SILENT" | "-FLAGS.SILENT"), "(\\Seen)"] => {
            for uid in uids(set) {
                let flags = &mut state.mails.get_mut(&uid).unwrap().flags;
                flags.retain(|flag| *flag != "\\Seen");
                if sign.starts_with('+') {
                    flags.push("\\Seen");
                }
            }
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
        altrbox_mail::login_over(client, credentials).await
    }
}

async fn start(
    folder: &Path,
    accounts: &[(&'static str, &Shared)],
    secrets: &Arc<FakeSecrets>,
) -> Engine {
    Engine::start(
        Deps {
            store: Arc::new(altrbox_store::SqliteStore::open(&folder.join("altrbox.db")).unwrap()),
            mail: Arc::new(Server(accounts.iter().map(|(e, s)| (*e, (*s).clone())).collect())),
            secrets: secrets.clone(),
            renderer: Arc::new(altrbox_content::HtmlRenderer::new()),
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
    .expect("the engine did not finish in time");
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
    // A drop halfway through the first scan.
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

    // Only the first account, keeping the three newest.
    let mut selection = trash(&[SHOP], TrashScope::KeepLatest { count: 3 });
    selection.account_ids = Some(vec![first.id]);

    let undone = engine.preview_trash(selection.clone()).await.unwrap();
    let operation = engine.confirm_trash(&undone.preview_id, false).await.unwrap();
    engine.undo_operation(operation.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(one.lock().unwrap().trash.is_empty());

    let preview = engine.preview_trash(selection).await.unwrap();
    assert_eq!(preview.total, 897);
    // A new message arrives and the connection drops right after the first MOVE.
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
        assert!(moved == expected, "other messages were moved");
        assert!(state.mails.contains_key(&5000));
    }
    assert!(two.lock().unwrap().trash.is_empty());

    // Reading: the HTML is sanitized and it is marked as read in Gmail.
    let messages = engine
        .list_messages(MessageQuery {
            account_ids: None,
            group_by: GroupBy::Address,
            key: Some(BANK.into()),
            inbox_only: false,
            category: None,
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

/// Measures only local work. Real time depends on Gmail.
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
    println!("50,000 messages in {:?}", begin.elapsed());
    let begin = Instant::now();
    let page = engine.list_senders(senders(GroupBy::Address)).await.unwrap();
    println!("sender list in {:?}", begin.elapsed());
    assert_eq!(page.total_messages, 50_000);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn labels_what_is_found_or_everything_else() {
    let mailbox = gmail(1200);
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FakeSecrets::default());
    let engine = start(folder.path(), &[("uno@example.test", &mailbox)], &secrets).await;
    let mut events = engine.subscribe();
    engine.add_account("uno@example.test", Secret::new("clave")).await.unwrap();
    synced(&mut events).await;
    assert_eq!(engine.list_labels(None).await.unwrap(), ["Envíos"]);
    let mut query = senders(GroupBy::Domain);
    query.category = Some(Category::Promotions);
    let page = engine.list_senders(query).await.unwrap();
    assert_eq!((page.total_groups, page.total_messages), (1, 120));

    // Subjects "Aviso N": everything from the shop without a 7.
    let mut request = MessageSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: Some(MessageSearch { text: "7".into(), exclude: true }),
        target: SelectionTarget::Senders {
            group_by: GroupBy::Domain,
            keys: vec!["tienda.test".into()],
            picked: vec![],
        },
    };
    let expected: Vec<u32> =
        (1..=1200).filter(|uid| uid % 4 != 0 && !uid.to_string().contains('7')).collect();
    assert_eq!(
        engine.add_label(request.clone(), " envíos ").await.unwrap() as usize,
        expected.len()
    );
    {
        let mut state = mailbox.lock().unwrap();
        assert!(state.created.is_empty());
        assert!(state.labeled.keys().copied().eq(expected));
        assert!(state.labeled.values().all(|label| label == r#"("Env&AO0-os")"#));
        state.labeled.clear();
    }

    request.target = SelectionTarget::Senders {
        group_by: GroupBy::Address,
        keys: vec![BANK.into()],
        picked: vec![],
    };
    request.search = None;
    assert_eq!(engine.add_label(request.clone(), "Mi \"banco\"").await.unwrap(), 300);
    let error = engine.add_label(request.clone(), "\\Trash").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let read = || {
        let state = mailbox.lock().unwrap();
        let read = state.mails.iter().filter(|(_, mail)| mail.flags.contains(&"\\Seen"));
        read.map(|(uid, _)| *uid).collect::<Vec<_>>()
    };
    let before = read();
    let bank: Vec<u32> = (1..=1200).filter(|uid| uid % 4 == 0).collect();
    assert_eq!(engine.set_seen(request.clone(), true).await.unwrap(), 300);
    assert!(bank.iter().all(|uid| read().contains(uid)));
    assert_eq!(engine.set_seen(request, false).await.unwrap(), 300);
    let others: Vec<u32> = before.into_iter().filter(|uid| uid % 4 != 0).collect();
    assert_eq!(read(), others);
    {
        let state = mailbox.lock().unwrap();
        assert_eq!(state.created, [r#""Mi \"banco\"""#]);
        assert!(state.labeled.values().all(|label| label == r#"("Mi \"banco\"")"#));
        assert!(state.trash.is_empty() && state.unexpected.is_empty() && state.mails.len() == 1200);
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn archive_and_restore_inbox_through_imap() {
    let mailbox = gmail(4);
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FakeSecrets::default());
    let engine = start(folder.path(), &[("uno@example.test", &mailbox)], &secrets).await;
    let mut events = engine.subscribe();
    engine.add_account("uno@example.test", Secret::new("clave")).await.unwrap();
    synced(&mut events).await;
    let mut selection = MessageSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: SelectionTarget::Senders {
            group_by: GroupBy::Address,
            keys: vec![SHOP.into()],
            picked: vec![],
        },
    };
    let archived = engine.set_in_inbox(selection.clone(), false).await.unwrap();
    assert_eq!(archived.len(), 3);
    assert!(engine.set_in_inbox(selection.clone(), false).await.unwrap().is_empty());
    selection.target = SelectionTarget::Messages { ids: archived.clone() };
    assert_eq!(engine.set_in_inbox(selection, true).await.unwrap(), archived);
    assert!(mailbox.lock().unwrap().unexpected.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn incoming_rule_archives_only_new_mail_and_updates_counts() {
    let mailbox = gmail(1);
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(FakeSecrets::default());
    let engine = start(folder.path(), &[("uno@example.test", &mailbox)], &secrets).await;
    let mut events = engine.subscribe();
    engine.add_account("uno@example.test", Secret::new("clave")).await.unwrap();
    synced(&mut events).await;
    until(&mut events, |event| matches!(event, EngineEvent::SyncStatus { running: false, .. }))
        .await;
    engine
        .save_rule(
            None,
            RuleDraft {
                enabled: true,
                senders: vec![SHOP.into()],
                search: None,
                action: RuleAction::Organize {
                    label: Some("Envíos".into()),
                    archive: true,
                    mark_seen: false,
                },
            },
        )
        .await
        .unwrap();
    mailbox.lock().unwrap().mails.insert(
        2,
        Mail { from: SHOP, subject: "Aviso nuevo".into(), labels: r#""\\Inbox""#, flags: vec![] },
    );
    engine.sync_now().await.unwrap();
    until(&mut events, |event| {
        matches!(event, EngineEvent::SyncStatus { running: false, error: None, .. })
    })
    .await;
    let scope = MailScope { account_ids: None, inbox_only: true, category: None, since: None };
    assert_eq!(
        engine
            .count_messages(vec![scope.clone(), MailScope { inbox_only: false, ..scope }])
            .await
            .unwrap(),
        [1, 2]
    );
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 1);
    {
        let state = mailbox.lock().unwrap();
        assert!(state.labeled.keys().copied().eq([2]));
        assert_eq!(state.mails[&2].labels, "");
        assert!(!state.mails[&1].labels.is_empty());
        assert!(state.unexpected.is_empty());
    }
    engine.shutdown().await;
}
