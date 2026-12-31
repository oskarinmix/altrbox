use std::{collections::HashMap, sync::Arc, time::Duration};

use altrbox_core::{fakes::*, store_contract::*, *};
use altrbox_engine::{Deps, Engine, EngineConfig};

const EMAIL: &str = "uno@example.test";
const SENDER: &str = "ofertas@example.test";

#[derive(Default)]
struct Fixture {
    store: Arc<FakeStore>,
    secrets: Arc<FakeSecrets>,
    clock: Arc<FakeClock>,
    mail: FakeMail,
    web: Arc<FakeWeb>,
}

impl Fixture {
    fn with_messages(messages: Vec<RemoteMessage>) -> Self {
        Self { mail: FakeMail::default().with_mailbox(EMAIL, messages), ..Self::default() }
    }

    async fn start(&self) -> Engine {
        Engine::start(
            Deps {
                store: self.store.clone(),
                mail: Arc::new(self.mail.clone()),
                secrets: self.secrets.clone(),
                clock: self.clock.clone(),
                renderer: Arc::new(FakeRenderer),
                web: self.web.clone(),
            },
            EngineConfig { batch_size: 1, move_chunk: 1, ..Default::default() },
        )
        .await
        .unwrap()
    }

    async fn seeded(&self) -> (Engine, Account) {
        let engine = self.start().await;
        let mut events = engine.subscribe();
        let account = engine.add_account(EMAIL, Secret::new("cl ave")).await.unwrap();
        while !matches!(
            events.recv().await.unwrap(),
            EngineEvent::SyncProgress { finished: true, .. }
        ) {}
        while !matches!(
            events.recv().await.unwrap(),
            EngineEvent::SyncStatus { running: false, error: None, .. }
        ) {}
        (engine, account)
    }

    async fn preview(&self, engine: &Engine) -> TrashPreview {
        engine.preview_trash(trash(&[SENDER], TrashScope::All)).await.unwrap()
    }
}

async fn completed(
    engine: &Engine,
    events: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
) -> Operation {
    let operation = loop {
        if let EngineEvent::OperationChanged { operation } = events.recv().await.unwrap()
            && !matches!(operation.state, OperationState::Waiting | OperationState::Running)
        {
            break operation;
        }
    };
    let listed = engine.list_operations().await.unwrap().contains(&operation);
    assert_eq!(listed, matches!(operation.state, OperationState::Partial | OperationState::Failed));
    operation
}

#[tokio::test(start_paused = true)]
async fn confirms_exactly_what_was_shown() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let preview = fixture.preview(&engine).await;
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.insert(2, message(2, SENDER, "Nueva oferta", 2));
    });
    engine.sync_now().await.unwrap();
    while !matches!(events.recv().await.unwrap(), EngineEvent::SyncProgress { finished: true, .. })
    {
    }
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    assert_eq!(
        engine.confirm_trash(&preview.preview_id, false).await.unwrap_err().code,
        ErrorCode::PreviewExpired
    );
    assert_eq!(completed(&engine, &mut events).await.moved, 1);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.trash[0].uid, 1);
        assert!(mail.messages.contains_key(&2));
    });
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn transactional_needs_acceptance_and_undo_before_deadline_touches_nothing() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Factura", 1)]);
    let (engine, _) = fixture.seeded().await;
    let preview = fixture.preview(&engine).await;
    assert_eq!(
        engine.confirm_trash(&preview.preview_id, false).await.unwrap_err().code,
        ErrorCode::ConfirmationRequired
    );
    let operation = engine.confirm_trash(&preview.preview_id, true).await.unwrap();
    assert_eq!(engine.undo_operation(operation.id).await.unwrap().state, OperationState::Undone);
    tokio::time::advance(Duration::from_secs(11)).await;
    engine.shutdown().await;
    fixture
        .mail
        .edit(EMAIL, |mail| assert!(!mail.calls.iter().any(|call| call == "move_to_trash")));
}

#[tokio::test(start_paused = true)]
async fn receipts_stay_unless_accepted() {
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        message(2, SENDER, "Factura", 2),
        message(3, SENDER, "Rebajas", 3),
    ]);
    let (engine, _) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let preview = fixture.preview(&engine).await;
    assert_eq!((preview.total, preview.transactional), (3, 1));
    assert_eq!((preview.size_bytes, preview.transactional_size_bytes), (300, 100));
    assert_eq!((preview.senders[0].count, preview.senders[0].transactional), (3, 1));
    let operation = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    assert_eq!(operation.total, 2);
    assert_eq!(completed(&engine, &mut events).await.moved, 2);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.messages.keys().copied().collect::<Vec<_>>(), [2]);
    });
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn cut_after_move_and_externally_deleted_messages_are_fine() {
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        message(2, SENDER, "Oferta", 2),
    ]);
    let (engine, _) = fixture.seeded().await;
    let preview = fixture.preview(&engine).await;
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.remove(&1);
        mail.drop_after_move = true;
    });
    let mut events = engine.subscribe();
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    assert_eq!(completed(&engine, &mut events).await.moved, 2);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.iter().filter(|call| *call == "move_to_trash").count(), 1)
    });
    engine.shutdown().await;
}

async fn sync_finished(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>, id: AccountId) {
    loop {
        if matches!(events.recv().await.unwrap(), EngineEvent::SyncProgress { account_id, finished: true, .. } if account_id == id)
        {
            return;
        }
    }
}

#[tokio::test]
async fn add_account_checks_before_saving() {
    let fixture = Fixture::with_messages(vec![]);
    let engine = fixture.start().await;
    for (script, code) in [
        (vec![Some(ErrorCode::AuthFailed)], ErrorCode::AuthFailed),
        (vec![None, Some(ErrorCode::AllMailHidden)], ErrorCode::AllMailHidden),
    ] {
        fixture.mail.edit(EMAIL, |mail| mail.script = script);
        assert_eq!(
            engine
                .add_account(" UNO@Example.Test ", Secret::new("c l a v e"))
                .await
                .unwrap_err()
                .code,
            code
        );
        assert!(engine.list_accounts().await.unwrap().is_empty());
        assert_eq!(fixture.secrets.get(EMAIL).unwrap_err().code, ErrorCode::NotFound);
    }
    let mut events = engine.subscribe();
    let account = engine.add_account(" UNO@Example.Test ", Secret::new("c l a v e")).await.unwrap();
    assert_eq!(account.email, EMAIL);
    assert_eq!(fixture.secrets.get(EMAIL).unwrap(), Secret::new("clave"));
    sync_finished(&mut events, account.id).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn remove_account_leaves_no_trace() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, account) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let calls = fixture.mail.edit(EMAIL, |mail| mail.calls.len());
    engine.remove_account(account.id).await.unwrap();
    assert_eq!(events.recv().await.unwrap(), EngineEvent::SendersChanged);
    assert!(engine.list_accounts().await.unwrap().is_empty());
    assert_eq!(engine.list_senders(senders(GroupBy::Address)).await.unwrap().total_messages, 0);
    assert_eq!(fixture.secrets.get(EMAIL).unwrap_err().code, ErrorCode::NotFound);
    engine.sync_now().await.unwrap();
    engine.shutdown().await;
    assert_eq!(fixture.mail.edit(EMAIL, |mail| mail.calls.len()), calls);
}

const SECOND: &str = "dos@example.test";

#[tokio::test]
async fn auth_failure_marks_only_that_account() {
    let mut fixture = Fixture::with_messages(vec![]);
    fixture.mail = fixture.mail.with_mailbox(SECOND, vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, first) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let second = engine.add_account(SECOND, Secret::new("clave")).await.unwrap();
    sync_finished(&mut events, second.id).await;
    fixture.mail.edit(EMAIL, |mail| mail.password = "nueva".into());
    engine.sync_now().await.unwrap();
    let (mut needs_reconnect, mut synced) = (false, false);
    while !(needs_reconnect && synced) {
        match events.recv().await.unwrap() {
            EngineEvent::AccountStatusChanged {
                account_id,
                status: AccountStatus::NeedsReconnect,
            } => {
                assert_eq!(account_id, first.id);
                needs_reconnect = true;
            }
            EngineEvent::SyncProgress { account_id, finished: true, .. }
                if account_id == second.id =>
            {
                synced = true
            }
            _ => {}
        }
    }
    engine.reconnect_account(first.id, Secret::new("nu eva")).await.unwrap();
    sync_finished(&mut events, first.id).await;
    assert!(
        engine
            .list_accounts()
            .await
            .unwrap()
            .iter()
            .all(|account| account.status == AccountStatus::Ok)
    );
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn scans_newest_first_and_resumes_with_backoff() {
    let fixture = Fixture::with_messages(
        (1..=3).map(|uid| message(uid, SENDER, "Oferta", i64::from(uid))).collect(),
    );
    let engine = fixture.start().await;
    let mut events = engine.subscribe();
    fixture.mail.edit(EMAIL, |mail| {
        mail.script = vec![None; 7];
        mail.script.extend([Some(ErrorCode::Network), Some(ErrorCode::RateLimited)]);
    });
    let start = tokio::time::Instant::now();
    let account = engine.add_account(EMAIL, Secret::new("clave")).await.unwrap();
    let analyzed = loop {
        if let EngineEvent::SyncProgress { analyzed, .. } = events.recv().await.unwrap() {
            break analyzed;
        }
    };
    assert_eq!(analyzed, 1);
    let state = fixture.store.sync_state(account.id).unwrap();
    assert_eq!((state.lowest_uid, state.highest_uid), (Some(3), Some(3)));
    sync_finished(&mut events, account.id).await;
    assert!(start.elapsed() >= Duration::from_secs(6));
    let calls = fixture.mail.edit(EMAIL, |mail| mail.calls.clone());
    assert_eq!(calls.iter().filter(|call| *call == "fetch_headers").count(), 4);
    assert_eq!(fixture.preview(&engine).await.total, 3);
    engine.shutdown().await;
}

/// Status notices up to the first one not running.
async fn sync_statuses(
    events: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
) -> Vec<(bool, Option<ErrorCode>)> {
    let mut seen = vec![];
    while seen.last().is_none_or(|(running, _)| *running) {
        if let EngineEvent::SyncStatus { running, error, .. } = events.recv().await.unwrap() {
            seen.push((running, error));
        }
    }
    seen
}

#[tokio::test(start_paused = true)]
async fn every_sync_reports_when_it_starts_and_ends() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut events = engine.subscribe();
    // Even with nothing new.
    engine.sync_now().await.unwrap();
    assert_eq!(sync_statuses(&mut events).await, [(true, None), (false, None)]);
    fixture.mail.edit(EMAIL, |mail| mail.script = vec![Some(ErrorCode::Network)]);
    engine.sync_now().await.unwrap();
    let offline = [(true, None), (false, Some(ErrorCode::Network))];
    assert_eq!(sync_statuses(&mut events).await, offline);
    // The retry notifies too.
    assert_eq!(sync_statuses(&mut events).await, [(true, None), (false, None)]);
    engine.shutdown().await;
}

/// An earlier version did not recognize Gmail labels: nothing showed as in the inbox and
/// sent mail was stored.
#[tokio::test]
async fn a_sync_repairs_what_was_saved_without_labels() {
    let sent = RemoteMessage { in_inbox: false, outgoing: true, ..message(2, EMAIL, "Hola", 2) };
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1), sent.clone()]);
    fixture.secrets.set(EMAIL, &Secret::new("clave")).unwrap();
    let account = fixture.store.add_account(&new_account(EMAIL)).unwrap();
    let wrong = [
        RemoteMessage { in_inbox: false, ..message(1, SENDER, "Oferta", 1) },
        RemoteMessage { outgoing: false, ..sent },
    ];
    let validity = fixture.mail.edit(EMAIL, |mail| mail.uid_validity);
    let state = SyncState {
        uid_validity: Some(validity),
        highest_uid: Some(2),
        lowest_uid: Some(1),
        backfill_done: true,
        ..Default::default()
    };
    fixture.store.save_batch(account.id, &wrong, &state).unwrap();
    let inbox = SenderQuery { inbox_only: true, ..senders(GroupBy::Address) };
    assert_eq!(fixture.store.list_senders(&inbox).unwrap().total_messages, 0);

    let engine = fixture.start().await;
    let mut events = engine.subscribe();
    engine.sync_now().await.unwrap();
    while fixture.store.sync_state(account.id).unwrap().last_sync_at.is_none() {
        events.recv().await.unwrap();
    }
    let page = engine.list_senders(senders(GroupBy::Address)).await.unwrap();
    assert_eq!(page.groups.iter().map(|g| g.key.as_str()).collect::<Vec<_>>(), [SENDER]);
    assert_eq!(engine.list_senders(inbox).await.unwrap().total_messages, 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn picks_up_changes() {
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        message(2, SENDER, "Oferta", 2),
    ]);
    let (engine, account) = fixture.seeded().await;
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.remove(&1);
        mail.messages.get_mut(&2).unwrap().seen = true;
        mail.messages.insert(3, message(3, SENDER, "Oferta", 3));
    });
    let mut events = engine.subscribe();
    engine.sync_now().await.unwrap();
    sync_finished(&mut events, account.id).await;
    let group = &engine.list_senders(senders(GroupBy::Address)).await.unwrap().groups[0];
    assert_eq!((group.count, group.unread, group.last_date), (2, 1, 3));
    assert_eq!(fixture.store.sync_state(account.id).unwrap().highest_uid, Some(3));
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn uid_validity_change_resets_and_never_moves_reused_uid() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, account) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let preview = fixture.preview(&engine).await;
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    fixture.mail.edit(EMAIL, |mail| {
        mail.uid_validity = 2;
        mail.messages.insert(1, message(1, SENDER, "Otra oferta", 2));
    });
    assert_eq!(completed(&engine, &mut events).await.state, OperationState::Cancelled);
    sync_finished(&mut events, account.id).await;
    assert_eq!(fixture.store.sync_state(account.id).unwrap().uid_validity, Some(2));
    assert_eq!(fixture.preview(&engine).await.total, 1);
    fixture.mail.edit(EMAIL, |mail| assert!(mail.trash.is_empty()));
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn executes_after_deadline_and_checks_current_protections() {
    let protected = "protegido@example.test";
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        message(2, SENDER, "Oferta", 2),
        message(3, SENDER, "Oferta", 3),
        message(4, protected, "Oferta", 4),
    ]);
    let (engine, _) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let preview = engine.preview_trash(trash(&[SENDER, protected], TrashScope::All)).await.unwrap();
    let op = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    engine.set_sender_protected(vec![protected.into()], true).await.unwrap();
    fixture.mail.edit(EMAIL, |mail| {
        assert!(mail.trash.is_empty());
        mail.messages.get_mut(&3).unwrap().flagged = true;
    });
    let done = completed(&engine, &mut events).await;
    assert_eq!((done.moved, done.skipped, done.failed), (2, 2, 0));
    assert_eq!(engine.undo_operation(op.id).await.unwrap_err().code, ErrorCode::InvalidState);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.iter().filter(|call| *call == "move_to_trash").count(), 2);
        assert_eq!(mail.messages.keys().copied().collect::<Vec<_>>(), [3, 4]);
    });
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn trashes_whole_senders_with_emails_picked_from_another() {
    let other = "avisos@otro.test";
    let mut starred = message(3, other, "Aviso", 3);
    starred.flagged = true;
    let mut kept = message(2, SENDER, "Oferta", 2);
    kept.flagged = true;
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        kept,
        starred,
        message(4, other, "Aviso", 4),
    ]);
    let (engine, _) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let mut starred = trash(&[other], TrashScope::OlderThan { date: 4 });
    let TrashTarget::Senders { include_flagged, .. } = &mut starred.target else { unreachable!() };
    *include_flagged = true;
    let starred = fixture.store.select_trash_targets(&starred).unwrap().messages[0].id;
    let mut selection = trash(&[SENDER], TrashScope::All);
    let TrashTarget::Senders { picked, .. } = &mut selection.target else { unreachable!() };
    picked.push(starred);
    // The sender's starred one stays; the one picked by hand goes even if starred.
    let preview = engine.preview_trash(selection).await.unwrap();
    assert_eq!((preview.total, preview.skipped_flagged), (2, 1));
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    let done = completed(&engine, &mut events).await;
    assert_eq!((done.moved, done.skipped, done.failed), (2, 0, 0));
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.messages.keys().copied().collect::<Vec<_>>(), [2, 4]);
    });
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn partial_failure_reports_and_resumes_only_failed_items() {
    let mut fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    fixture.mail = fixture.mail.with_mailbox(SECOND, vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let account = engine.add_account(SECOND, Secret::new("clave")).await.unwrap();
    sync_finished(&mut events, account.id).await;
    fixture.mail.edit(SECOND, |mail| mail.supports_move = false);
    let preview = fixture.preview(&engine).await;
    let op = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    let partial = completed(&engine, &mut events).await;
    assert_eq!(
        (partial.state, partial.moved, partial.failed, partial.error.as_deref()),
        (OperationState::Partial, 1, 1, Some("unsupported"))
    );
    fixture.mail.edit(SECOND, |mail| {
        assert_eq!(mail.calls.iter().filter(|call| *call == "move_to_trash").count(), 1);
        mail.supports_move = true;
    });
    engine.resume_operation(op.id).await.unwrap();
    let done = completed(&engine, &mut events).await;
    assert_eq!(
        (done.state, done.moved, done.failed, done.error),
        (OperationState::Done, 2, 0, None)
    );
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.iter().filter(|call| *call == "move_to_trash").count(), 1)
    });
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn restart_pauses_waiting_operations_and_recovers_running_operations() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    let preview = fixture.preview(&engine).await;
    let op = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    engine.shutdown().await;

    let engine = fixture.start().await;
    assert_eq!(engine.list_operations().await.unwrap()[0].state, OperationState::Paused);
    assert_eq!(engine.undo_operation(op.id).await.unwrap().state, OperationState::Undone);
    let preview = fixture.preview(&engine).await;
    let op = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    engine.shutdown().await;

    // Simulates a shutdown between UID MOVE and the local record of the result.
    fixture
        .store
        .transition_operation(op.id, &[OperationState::Waiting], OperationState::Running, None)
        .unwrap();
    fixture.mail.edit(EMAIL, |mail| {
        let moved = mail.messages.remove(&1).unwrap();
        mail.trash.push(moved);
    });
    let engine = fixture.start().await;
    let mut events = engine.subscribe();
    let state =
        engine.list_operations().await.unwrap().into_iter().find(|item| item.id == op.id).unwrap();
    let done = if state.state == OperationState::Done {
        state
    } else {
        completed(&engine, &mut events).await
    };
    assert_eq!((done.state, done.moved), (OperationState::Done, 1));
    fixture
        .mail
        .edit(EMAIL, |mail| assert!(!mail.calls.iter().any(|call| call == "move_to_trash")));
    engine.shutdown().await;
}

#[tokio::test]
async fn open_message_caches_and_marks_seen_even_after_mark_failure() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    let id =
        fixture.store.select_trash_targets(&trash(&[SENDER], TrashScope::All)).unwrap().messages[0]
            .id;
    fixture.mail.edit(EMAIL, |mail| mail.script = vec![None, None, None, Some(ErrorCode::Network)]);
    let opened = engine.open_message(id).await.unwrap();
    assert_eq!(opened.content.html, "<p>Oferta</p>");
    assert!(!opened.message.seen);
    assert!(engine.open_message(id).await.unwrap().message.seen);
    assert!(engine.open_message(id).await.unwrap().message.seen);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.iter().filter(|call| *call == "fetch_raw").count(), 1)
    });
    engine.shutdown().await;
}

struct FailingSecrets;

impl SecretStore for FailingSecrets {
    fn set(&self, _: &str, _: &Secret) -> Result<()> {
        Err(AltrboxError::new(ErrorCode::SecretsUnavailable, "Simulated failure"))
    }

    fn get(&self, _: &str) -> Result<Secret> {
        Err(AltrboxError::new(ErrorCode::NotFound, "No password"))
    }

    fn delete(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn secret_failure_does_not_leave_an_account() {
    let fixture = Fixture::with_messages(vec![]);
    let engine = Engine::start(
        Deps {
            store: fixture.store.clone(),
            mail: Arc::new(fixture.mail),
            secrets: Arc::new(FailingSecrets),
            renderer: Arc::new(FakeRenderer),
            web: fixture.web,
            clock: fixture.clock,
        },
        EngineConfig::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        engine.add_account(EMAIL, Secret::new("clave")).await.unwrap_err().code,
        ErrorCode::SecretsUnavailable
    );
    assert!(engine.list_accounts().await.unwrap().is_empty());
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn preview_expiration_empty_and_overlapping_confirmations() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    let expired = fixture.preview(&engine).await;
    tokio::time::advance(Duration::from_secs(601)).await;
    assert_eq!(
        engine.confirm_trash(&expired.preview_id, false).await.unwrap_err().code,
        ErrorCode::PreviewExpired
    );
    let empty = engine.preview_trash(trash(&[], TrashScope::All)).await.unwrap();
    assert_eq!(
        engine.confirm_trash(&empty.preview_id, false).await.unwrap_err().code,
        ErrorCode::InvalidInput
    );
    let first = fixture.preview(&engine).await;
    let second = fixture.preview(&engine).await;
    let op = engine.confirm_trash(&first.preview_id, false).await.unwrap();
    assert_eq!(
        engine.confirm_trash(&second.preview_id, false).await.unwrap_err().code,
        ErrorCode::PreviewExpired
    );
    engine.undo_operation(op.id).await.unwrap();
    engine.shutdown().await;
}

fn unsubscribe_message(uid: u32, sender: &str, url: &str, one_click: bool) -> RemoteMessage {
    RemoteMessage {
        unsubscribe: Some(UnsubscribeHeaders {
            list_unsubscribe: url.into(),
            list_unsubscribe_post: one_click.then(|| "List-Unsubscribe=One-Click".into()),
            dkim_pass: one_click,
        }),
        ..message(uid, sender, "Oferta", i64::from(uid))
    }
}

#[tokio::test]
async fn unsubscribe_runs_each_account() {
    let url = "https://example.test/unsubscribe";
    let failing_url = "https://example.test/fail";
    let mut fixture = Fixture::with_messages(vec![
        unsubscribe_message(1, SENDER, url, true),
        unsubscribe_message(2, "enlace@example.test", url, false),
        unsubscribe_message(3, "correo@example.test", "mailto:bajas@example.test", false),
    ]);
    fixture.mail =
        fixture.mail.with_mailbox(SECOND, vec![unsubscribe_message(1, SENDER, failing_url, true)]);
    fixture.web.failing.lock().unwrap().insert(failing_url.into());
    let (engine, first) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let second = engine.add_account(SECOND, Secret::new("clave")).await.unwrap();
    sync_finished(&mut events, second.id).await;
    let preview = engine
        .preview_unsubscribe(None, GroupBy::Domain, vec!["example.test".into()])
        .await
        .unwrap();
    let items = engine.confirm_unsubscribe(&preview.preview_id).await.unwrap();
    assert_eq!(items.len(), 4);
    assert!(
        items.iter().any(
            |item| item.account_id == first.id && item.outcome == UnsubscribeOutcome::Requested
        )
    );
    assert!(items.iter().any(|item| item.account_id == second.id
        && item.outcome == UnsubscribeOutcome::Failed { code: ErrorCode::Network }));
    assert!(items.iter().any(|item| matches!(item.outcome, UnsubscribeOutcome::NeedsMail { .. })));
    assert!(
        items.iter().any(|item| matches!(item.outcome, UnsubscribeOutcome::OpenBrowser { .. }))
    );
    assert_eq!(*fixture.web.calls.lock().unwrap(), [url, failing_url]);
    let group = engine
        .list_senders(senders(GroupBy::Address))
        .await
        .unwrap()
        .groups
        .into_iter()
        .find(|group| group.key == SENDER)
        .unwrap();
    assert_eq!(group.unsubscribe_requested_at, Some(0));
    engine.shutdown().await;
}

struct ImageRenderer;

impl ContentRenderer for ImageRenderer {
    fn render(&self, _: &[u8]) -> Result<RenderedMessage> {
        Ok(RenderedMessage {
            html: "<p>Contenido</p>".into(),
            remote_images: (0..9)
                .map(|index| format!("https://example.test/{index}.png"))
                .collect(),
            attachments: vec![],
        })
    }

    fn with_images(&self, html: &str, images: &[FetchedImage]) -> String {
        FakeRenderer.with_images(html, images)
    }
}

#[derive(Default)]
struct ImageWeb {
    active: std::sync::atomic::AtomicUsize,
    maximum: std::sync::atomic::AtomicUsize,
    fake: FakeWeb,
}

impl WebActions for ImageWeb {
    fn unsubscribe_method(&self, headers: &UnsubscribeHeaders) -> UnsubscribeMethod {
        self.fake.unsubscribe_method(headers)
    }

    fn one_click_unsubscribe<'a, 'b, 'future>(
        &'a self,
        url: &'b str,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send + 'future>>
    where
        'a: 'future,
        'b: 'future,
        Self: 'future,
    {
        self.fake.one_click_unsubscribe(url)
    }

    fn fetch_image<'a, 'b, 'future>(
        &'a self,
        url: &'b str,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<FetchedImage>> + Send + 'future>>
    where
        'a: 'future,
        'b: 'future,
        Self: 'future,
    {
        use std::sync::atomic::Ordering::SeqCst;
        Box::pin(async move {
            let active = self.active.fetch_add(1, SeqCst) + 1;
            self.maximum.fetch_max(active, SeqCst);
            tokio::time::sleep(Duration::from_millis(10)).await;
            self.active.fetch_sub(1, SeqCst);
            if url.ends_with("/1.png") {
                Err(AltrboxError::new(ErrorCode::Network, "Simulated failure"))
            } else {
                self.fake.fetch_image(url).await
            }
        })
    }
}

#[tokio::test(start_paused = true)]
async fn load_remote_images_skips_failures() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let web = Arc::new(ImageWeb::default());
    let engine = Engine::start(
        Deps {
            store: fixture.store.clone(),
            mail: Arc::new(fixture.mail),
            secrets: fixture.secrets,
            renderer: Arc::new(ImageRenderer),
            web: web.clone(),
            clock: fixture.clock,
        },
        EngineConfig::default(),
    )
    .await
    .unwrap();
    let mut events = engine.subscribe();
    let account = engine.add_account(EMAIL, Secret::new("clave")).await.unwrap();
    sync_finished(&mut events, account.id).await;
    let id =
        fixture.store.select_trash_targets(&trash(&[SENDER], TrashScope::All)).unwrap().messages[0]
            .id;
    let html = engine.load_remote_images(id).await.unwrap();
    assert_eq!(html, "<p>Contenido</p><!-- 8 images -->");
    assert_eq!(web.maximum.load(std::sync::atomic::Ordering::SeqCst), 6);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn resume_failed_operation_cannot_move_uid_reused_after_sync_reset() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, account) = fixture.seeded().await;
    fixture.mail.edit(EMAIL, |mail| mail.supports_move = false);
    let mut events = engine.subscribe();
    let preview = fixture.preview(&engine).await;
    let operation = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    assert_eq!(completed(&engine, &mut events).await.state, OperationState::Failed);

    fixture.mail.edit(EMAIL, |mail| {
        mail.supports_move = true;
        mail.uid_validity = 2;
        mail.messages.insert(1, message(1, SENDER, "Otra oferta", 10));
    });
    engine.sync_now().await.unwrap();
    sync_finished(&mut events, account.id).await;
    engine.resume_operation(operation.id).await.unwrap();
    let done = completed(&engine, &mut events).await;
    assert_eq!((done.moved, done.skipped), (0, 1));
    fixture.mail.edit(EMAIL, |mail| assert!(mail.trash.is_empty()));
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn resume_paused_operation_executes_confirmed_messages() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, _) = fixture.seeded().await;
    let preview = fixture.preview(&engine).await;
    let operation = engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    engine.shutdown().await;

    let engine = fixture.start().await;
    let mut events = engine.subscribe();
    assert_eq!(engine.resume_operation(operation.id).await.unwrap().state, OperationState::Running);
    assert_eq!(completed(&engine, &mut events).await.moved, 1);
    engine.shutdown().await;
}

#[derive(Default)]
struct ConnectionProbe {
    mail: FakeMail,
    active: std::sync::atomic::AtomicUsize,
    maximum: std::sync::atomic::AtomicUsize,
}

impl MailConnector for ConnectionProbe {
    fn connect<'a, 'b, 'future>(
        &'a self,
        credentials: &'b Credentials,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Box<dyn MailSession>>> + Send + 'future>>
    where
        'a: 'future,
        'b: 'future,
        Self: 'future,
    {
        use std::sync::atomic::Ordering::SeqCst;
        Box::pin(async move {
            let count = self.active.fetch_add(1, SeqCst) + 1;
            self.maximum.fetch_max(count, SeqCst);
            tokio::time::sleep(Duration::from_millis(100)).await;
            let session = self.mail.connect(credentials).await;
            self.active.fetch_sub(1, SeqCst);
            session
        })
    }
}

#[tokio::test(start_paused = true)]
async fn synchronization_and_actions_share_a_connection_gate() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let mail = Arc::new(ConnectionProbe { mail: fixture.mail.clone(), ..Default::default() });
    let engine = Engine::start(
        Deps {
            store: fixture.store.clone(),
            mail: mail.clone(),
            secrets: fixture.secrets.clone(),
            renderer: Arc::new(FakeRenderer),
            web: fixture.web.clone(),
            clock: fixture.clock.clone(),
        },
        EngineConfig { undo: Duration::ZERO, ..Default::default() },
    )
    .await
    .unwrap();
    let mut events = engine.subscribe();
    let account = engine.add_account(EMAIL, Secret::new("clave")).await.unwrap();
    sync_finished(&mut events, account.id).await;
    let preview = fixture.preview(&engine).await;
    engine.sync_now().await.unwrap();
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    assert_eq!(completed(&engine, &mut events).await.moved, 1);
    assert_eq!(mail.maximum.load(std::sync::atomic::Ordering::SeqCst), 1);
    engine.shutdown().await;
}

/// Takes ten seconds per header batch, like a large mailbox.
struct SlowMail(FakeMail);
struct SlowSession(Box<dyn MailSession>);

#[async_trait::async_trait]
impl MailConnector for SlowMail {
    async fn connect(&self, credentials: &Credentials) -> Result<Box<dyn MailSession>> {
        Ok(Box::new(SlowSession(self.0.connect(credentials).await?)))
    }
}

#[async_trait::async_trait]
impl MailSession for SlowSession {
    async fn folders(&mut self) -> Result<MailFolders> {
        self.0.folders().await
    }
    async fn open_all_mail(&mut self, folder: &str) -> Result<MailboxStatus> {
        self.0.open_all_mail(folder).await
    }
    async fn list_uids(&mut self, first: u32, last: u32) -> Result<Vec<u32>> {
        self.0.list_uids(first, last).await
    }
    async fn fetch_headers(&mut self, uids: &[u32]) -> Result<Vec<RemoteMessage>> {
        tokio::time::sleep(Duration::from_secs(10)).await;
        self.0.fetch_headers(uids).await
    }
    async fn fetch_flags(&mut self, uids: &[u32]) -> Result<Vec<RemoteFlags>> {
        self.0.fetch_flags(uids).await
    }
    async fn categories(&mut self, first: u32, last: u32) -> Result<HashMap<u32, Category>> {
        self.0.categories(first, last).await
    }
    async fn fetch_raw(&mut self, uid: u32) -> Result<Vec<u8>> {
        self.0.fetch_raw(uid).await
    }
    async fn set_seen(&mut self, uids: &[u32], seen: bool) -> Result<()> {
        self.0.set_seen(uids, seen).await
    }
    async fn set_in_inbox(&mut self, uids: &[u32], in_inbox: bool) -> Result<()> {
        self.0.set_in_inbox(uids, in_inbox).await
    }
    async fn move_to_trash(&mut self, uids: &[u32], trash: &str) -> Result<()> {
        self.0.move_to_trash(uids, trash).await
    }
    async fn labels(&mut self) -> Result<Vec<String>> {
        self.0.labels().await
    }
    async fn create_label(&mut self, name: &str) -> Result<()> {
        self.0.create_label(name).await
    }
    async fn add_label(&mut self, uids: &[u32], name: &str) -> Result<()> {
        self.0.add_label(uids, name).await
    }
}

/// Starts a slow scan of 50 messages and returns the first one that appears.
async fn slow_scan(fixture: &Fixture) -> (Engine, Account, MessageId) {
    let engine = Engine::start(
        Deps {
            store: fixture.store.clone(),
            mail: Arc::new(SlowMail(fixture.mail.clone())),
            secrets: fixture.secrets.clone(),
            renderer: Arc::new(FakeRenderer),
            web: fixture.web.clone(),
            clock: fixture.clock.clone(),
        },
        EngineConfig { batch_size: 1, undo: Duration::ZERO, ..Default::default() },
    )
    .await
    .unwrap();
    let mut events = engine.subscribe();
    let account = engine.add_account(EMAIL, Secret::new("clave")).await.unwrap();
    while !matches!(events.recv().await.unwrap(), EngineEvent::SyncProgress { .. }) {}
    let targets = fixture.store.select_trash_targets(&trash(&[SENDER], TrashScope::All)).unwrap();
    (engine, account, targets.messages[0].id)
}

fn fifty() -> Vec<RemoteMessage> {
    (1..=50).map(|uid| message(uid, SENDER, "Oferta", i64::from(uid))).collect()
}

#[tokio::test(start_paused = true)]
async fn reading_and_trashing_do_not_wait_for_the_first_scan() {
    let fixture = Fixture::with_messages(fifty());
    let (engine, account, id) = slow_scan(&fixture).await;
    let mut events = engine.subscribe();
    let start = tokio::time::Instant::now();
    engine.open_message(id).await.unwrap();
    let preview = fixture.preview(&engine).await;
    engine.confirm_trash(&preview.preview_id, false).await.unwrap();
    let moved = completed(&engine, &mut events).await.moved;
    assert_eq!(moved, preview.total);
    assert!(start.elapsed() < Duration::from_secs(60), "took {:?}", start.elapsed());
    sync_finished(&mut events, account.id).await;
    assert_eq!(fixture.preview(&engine).await.total, 50 - moved);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn mailbox_reset_during_a_scan_starts_over() {
    let fixture = Fixture::with_messages(fifty());
    let (engine, account, id) = slow_scan(&fixture).await;
    let mut events = engine.subscribe();
    fixture.mail.edit(EMAIL, |mail| {
        mail.uid_validity = 2;
        mail.messages = [(50, message(50, "otro@example.test", "Otro", 1))].into();
    });
    let error = engine.open_message(id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::UidValidityChanged);
    sync_finished(&mut events, account.id).await;
    let page = engine.list_senders(senders(GroupBy::Address)).await.unwrap();
    assert_eq!((page.total_messages, page.groups[0].key.as_str()), (1, "otro@example.test"));
    assert_eq!(fixture.store.sync_state(account.id).unwrap().uid_validity, Some(2));
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn offline_requests_do_not_pile_up() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, account) = fixture.seeded().await;
    let mut events = engine.subscribe();
    fixture.mail.edit(EMAIL, |mail| {
        mail.calls.clear();
        mail.script = vec![Some(ErrorCode::Network); 1000];
    });
    for _ in 0..40 {
        engine.sync_now().await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    fixture.mail.edit(EMAIL, |mail| mail.script.clear());
    engine.sync_now().await.unwrap();
    sync_finished(&mut events, account.id).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    let scans = fixture.mail.edit(EMAIL, |m| m.calls.iter().filter(|c| *c == "list_uids").count());
    assert!(scans <= 2, "{scans} scans in a row");
    engine.shutdown().await;
}

#[tokio::test]
async fn labels_only_the_chosen_messages_and_can_be_repeated() {
    let mut starred = message(3, SENDER, "Oferta", 3);
    starred.flagged = true;
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        message(2, SENDER, "Oferta", 2),
        starred,
    ]);
    let (engine, _) = fixture.seeded().await;
    engine.set_sender_protected(vec![SENDER.into()], true).await.unwrap();
    let page = engine
        .list_messages(MessageQuery {
            account_ids: None,
            group_by: GroupBy::Address,
            key: None,
            inbox_only: false,
            category: None,
            since: None,
            search: None,
            offset: 0,
            limit: 10,
        })
        .await
        .unwrap();
    let ids = page.messages.iter().filter(|m| m.date >= 2).map(|m| m.id).collect();
    let request = MessageSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: SelectionTarget::Messages { ids },
    };
    // A drop halfway: the label is already created and one of the messages labeled.
    fixture.mail.edit(EMAIL, |mail| {
        mail.calls.clear();
        mail.script = vec![None, None, None, None, None, Some(ErrorCode::Network)];
    });
    let error = engine.add_label(request.clone(), "Zelle").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Network);
    assert_eq!(engine.add_label(request, "Zelle").await.unwrap(), 2);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.iter().filter(|call| *call == "create_label").count(), 1);
        assert_eq!(mail.labels["Zelle"], [2, 3].into());
        assert_eq!(mail.messages.len(), 3);
    });
    engine.shutdown().await;
}

#[tokio::test]
async fn marks_as_opened_or_not_and_keeps_what_was_done_before_a_cut() {
    let mut read = message(2, SENDER, "Oferta", 2);
    read.seen = true;
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        read,
        message(3, SENDER, "Oferta", 3),
        message(4, "avisos@otro.test", "Aviso", 4),
    ]);
    let (engine, _) = fixture.seeded().await;
    let selection = MessageSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: SelectionTarget::Senders {
            group_by: GroupBy::Address,
            keys: vec![SENDER.into()],
            picked: vec![],
        },
    };
    let seen = async || {
        let query = MessageQuery {
            account_ids: None,
            group_by: GroupBy::Address,
            key: None,
            inbox_only: false,
            category: None,
            since: None,
            search: None,
            offset: 0,
            limit: 10,
        };
        let page = engine.list_messages(query).await.unwrap();
        let shown = page.messages.iter().filter(|m| m.seen).count();
        let gmail = fixture.mail.edit(EMAIL, |m| m.messages.values().filter(|m| m.seen).count());
        assert_eq!(shown, gmail);
        shown
    };
    assert_eq!(seen().await, 1);
    assert_eq!(engine.set_seen(selection.clone(), true).await.unwrap(), 3);
    assert_eq!(seen().await, 3);

    // The drop comes after the first batch: what was already marked shows at once.
    let mut events = engine.subscribe();
    fixture.mail.edit(EMAIL, |mail| {
        mail.script = vec![None, None, None, Some(ErrorCode::Network)];
    });
    let error = engine.set_seen(selection.clone(), false).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Network);
    assert_eq!(seen().await, 2);
    while !matches!(events.recv().await.unwrap(), EngineEvent::SendersChanged) {}
    assert_eq!(engine.set_seen(selection, false).await.unwrap(), 3);
    assert_eq!(seen().await, 0);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn categories_follow_gmail_and_are_optional() {
    let fixture = Fixture::with_messages(vec![
        message(1, SENDER, "Oferta", 1),
        message(2, SENDER, "Aviso", 2),
        message(3, SENDER, "Hola", 3),
    ]);
    fixture.mail.edit(EMAIL, |mail| {
        mail.categories = [(1, Category::Promotions), (2, Category::Updates)].into();
    });
    let (engine, account) = fixture.seeded().await;
    let mut events = engine.subscribe();
    let count = async |category| {
        let query = SenderQuery { category: Some(category), ..senders(GroupBy::Domain) };
        engine.list_senders(query).await.unwrap().total_messages
    };
    assert_eq!(count(Category::Promotions).await, 1);
    assert_eq!(count(Category::Updates).await, 1);
    assert_eq!(count(Category::Primary).await, 1);

    // Changed in Gmail, plus a new message.
    fixture.mail.edit(EMAIL, |mail| {
        mail.categories = [(1, Category::Promotions), (2, Category::Promotions)].into();
        mail.categories.insert(4, Category::Social);
        mail.messages.insert(4, message(4, SENDER, "Nuevo", 4));
    });
    engine.sync_now().await.unwrap();
    sync_finished(&mut events, account.id).await;
    assert_eq!(count(Category::Promotions).await, 2);
    assert_eq!(count(Category::Updates).await, 0);
    assert_eq!(count(Category::Social).await, 1);

    // If Gmail does not give them, the message syncs anyway and is not classified blindly.
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.insert(5, message(5, SENDER, "Otro", 5));
        mail.calls.clear();
        mail.script = vec![None, None, None, Some(ErrorCode::Unsupported)];
    });
    engine.sync_now().await.unwrap();
    sync_finished(&mut events, account.id).await;
    fixture.mail.edit(EMAIL, |mail| assert_eq!(mail.calls[3], "categories"));
    assert_eq!(engine.list_senders(senders(GroupBy::Domain)).await.unwrap().total_messages, 5);
    assert_eq!(count(Category::Primary).await, 1);
    engine.shutdown().await;
}

fn rule(action: RuleAction) -> RuleDraft {
    RuleDraft { enabled: true, senders: vec![SENDER.into()], search: None, action }
}

async fn sync_rules(engine: &Engine, events: &mut tokio::sync::broadcast::Receiver<EngineEvent>) {
    engine.sync_now().await.unwrap();
    loop {
        if let EngineEvent::SyncStatus { running: false, error, .. } = events.recv().await.unwrap()
        {
            assert_eq!(error, None);
            return;
        }
    }
}

#[tokio::test]
async fn organizes_new_mail_but_not_initial_scan_or_disabled_rules() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    fixture
        .store
        .save_rule(
            None,
            &rule(RuleAction::Organize {
                label: Some("Compras".into()),
                archive: true,
                mark_seen: true,
            }),
        )
        .unwrap();
    let (engine, _) = fixture.seeded().await;
    let mut events = engine.subscribe();
    fixture.mail.edit(EMAIL, |mail| {
        let mut incoming = message(2, SENDER, "Oferta nueva", 2);
        incoming.in_inbox = true;
        mail.messages.insert(2, incoming);
    });
    sync_rules(&engine, &mut events).await;
    fixture.mail.edit(EMAIL, |mail| {
        assert!(mail.labels["Compras"].iter().copied().eq([2]));
        assert!(!mail.messages[&2].in_inbox);
        assert!(mail.messages[&2].seen);
    });
    let saved = engine.list_rules().await.unwrap().remove(0);
    assert_eq!(saved.applied, 1);
    let mut disabled = saved.draft;
    disabled.enabled = false;
    engine.save_rule(Some(saved.id), disabled).await.unwrap();
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.insert(3, message(3, SENDER, "Oferta nueva", 3));
    });
    sync_rules(&engine, &mut events).await;
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 1);
    fixture.mail.edit(EMAIL, |mail| assert!(!mail.labels["Compras"].contains(&3)));
    engine.shutdown().await;
}

#[tokio::test]
async fn rule_trash_keeps_protected_flagged_and_transactional_and_can_be_undone() {
    let fixture = Fixture::with_messages(Vec::new());
    let (engine, _) = fixture.seeded().await;
    let draft = RuleDraft {
        senders: vec!["example.test".into()],
        ..rule(RuleAction::Trash { keep_transactional: true })
    };
    let saved = engine.save_rule(None, draft.clone()).await.unwrap();
    engine.save_rule(None, draft.clone()).await.unwrap();
    engine.set_sender_protected(vec!["protected@example.test".into()], true).await.unwrap();
    let mut events = engine.subscribe();
    fixture.mail.edit(EMAIL, |mail| {
        let mut flagged = message(2, SENDER, "Oferta", 2);
        flagged.flagged = true;
        for row in [
            message(1, SENDER, "Oferta", 1),
            flagged,
            message(3, SENDER, "Factura", 3),
            message(4, "protected@example.test", "Oferta", 4),
        ] {
            mail.messages.insert(row.uid, row);
        }
    });
    sync_rules(&engine, &mut events).await;
    let operations = engine.list_operations().await.unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].total, 1);
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 1);
    engine.undo_operation(operations[0].id).await.unwrap();
    let preview = engine.preview_rule(draft).await.unwrap();
    assert_eq!((preview.total, preview.kept), (1, 3));
    assert_eq!(preview.samples.len(), 1);
    sync_rules(&engine, &mut events).await;
    assert!(engine.list_operations().await.unwrap().is_empty());
    assert_eq!(engine.apply_rule(saved.id).await.unwrap(), 1);
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 1);
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_cut_after_labeling_retries_without_counting_twice() {
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1)]);
    let (engine, account) = fixture.seeded().await;
    let saved = engine
        .save_rule(
            None,
            rule(RuleAction::Organize {
                label: Some("Compras".into()),
                archive: true,
                mark_seen: true,
            }),
        )
        .await
        .unwrap();
    fixture.mail.edit(EMAIL, |mail| {
        mail.calls.clear();
        mail.messages.insert(2, message(2, SENDER, "Oferta", 2));
        // Scan, label and drop while archiving.
        mail.script = vec![None; 9];
        mail.script.push(Some(ErrorCode::Network));
    });
    let mut events = engine.subscribe();
    engine.sync_now().await.unwrap();
    loop {
        if let EngineEvent::SyncStatus { running: false, error, .. } = events.recv().await.unwrap()
        {
            assert_eq!(error, Some(ErrorCode::Network));
            break;
        }
    }
    assert_eq!(fixture.store.sync_state(account.id).unwrap().highest_uid, Some(2));
    assert_eq!(fixture.store.rule_queue(account.id).unwrap().len(), 1);
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 0);
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.last().unwrap(), "set_in_inbox");
        assert!(mail.labels["Compras"].contains(&2));
    });
    tokio::time::advance(Duration::from_secs(3)).await;
    loop {
        if let EngineEvent::SyncStatus { running: false, error, .. } = events.recv().await.unwrap()
        {
            assert_eq!(error, None);
            break;
        }
    }
    assert!(fixture.store.rule_queue(account.id).unwrap().is_empty());
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 1);

    // A permanent rejection from Gmail consumes the queue without counting for the rule.
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.insert(3, message(3, SENDER, "Oferta", 3));
        mail.script = vec![None; 8];
        mail.script.push(Some(ErrorCode::InvalidInput));
    });
    sync_rules(&engine, &mut events).await;
    assert!(fixture.store.rule_queue(account.id).unwrap().is_empty());
    let rules = engine.list_rules().await.unwrap();
    assert_eq!((rules[0].id, rules[0].applied), (saved.id, 1));
    fixture.mail.edit(EMAIL, |mail| {
        assert_eq!(mail.calls.last().unwrap(), "add_label");
        assert!(mail.messages[&3].in_inbox);
    });
    engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn rescued_gmail_id_is_not_trashed_again() {
    let fixture = Fixture::with_messages(vec![]);
    let (engine, account) = fixture.seeded().await;
    engine.save_rule(None, rule(RuleAction::Trash { keep_transactional: false })).await.unwrap();
    fixture.mail.edit(EMAIL, |mail| {
        mail.messages.insert(1, message(1, SENDER, "Oferta", 1));
    });
    let mut events = engine.subscribe();
    sync_rules(&engine, &mut events).await;
    assert_eq!(completed(&engine, &mut events).await.moved, 1);
    fixture.mail.edit(EMAIL, |mail| {
        let mut rescued = mail.trash.pop().unwrap();
        rescued.uid = 2;
        mail.messages.insert(2, rescued);
    });
    sync_rules(&engine, &mut events).await;
    assert!(fixture.store.rule_queue(account.id).unwrap().is_empty());
    assert!(engine.list_operations().await.unwrap().is_empty());
    assert_eq!(engine.list_rules().await.unwrap()[0].applied, 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn inbox_changes_return_only_changed_ids_and_counts_follow_the_scope() {
    let mut archived = message(2, SENDER, "Oferta", 2);
    archived.in_inbox = false;
    let fixture = Fixture::with_messages(vec![message(1, SENDER, "Oferta", 1), archived]);
    let (engine, account) = fixture.seeded().await;
    let mut selection = MessageSelection {
        account_ids: Some(vec![account.id]),
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: SelectionTarget::Senders {
            group_by: GroupBy::Address,
            keys: vec![SENDER.into()],
            picked: vec![],
        },
    };
    let scope = MailScope {
        account_ids: Some(vec![account.id]),
        inbox_only: true,
        category: None,
        since: None,
    };
    let all = MailScope { inbox_only: false, ..scope.clone() };
    assert_eq!(engine.count_messages(vec![scope.clone(), all.clone()]).await.unwrap(), [1, 2]);
    let changed = engine.set_in_inbox(selection.clone(), false).await.unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(engine.count_messages(vec![scope.clone(), all]).await.unwrap(), [0, 2]);
    assert!(engine.set_in_inbox(selection.clone(), false).await.unwrap().is_empty());
    // Nobody chosen whole: only the one picked.
    selection.target = SelectionTarget::Senders {
        group_by: GroupBy::Address,
        keys: vec![],
        picked: changed.clone(),
    };
    assert_eq!(engine.set_in_inbox(selection, true).await.unwrap(), changed);
    assert_eq!(engine.count_messages(vec![scope]).await.unwrap(), [1]);
    engine.shutdown().await;
}
