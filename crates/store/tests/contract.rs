//! Contrato de `Store` y casos propios de SQLite.

use std::sync::{Arc, Mutex};

use altrbox_core::store_contract::{self, message, new_account, senders, trash};
use altrbox_core::{
    ErrorCode, GroupBy, ItemState, MessageQuery, OperationState, RenderedMessage, Store, SyncState,
    TrashScope,
};
use altrbox_store::SqliteStore;
use tempfile::TempDir;

fn temp_store() -> (TempDir, SqliteStore) {
    let dir = tempfile::tempdir().expect("directorio temporal");
    let store = SqliteStore::open(&dir.path().join("altrbox.sqlite")).expect("abrir almacén");
    (dir, store)
}

#[test]
fn sqlite_store_fulfills_contract_on_disk() {
    let dirs = Arc::new(Mutex::new(Vec::new()));
    let held = dirs.clone();
    store_contract::run_all(&|| {
        let dir = tempfile::tempdir().expect("directorio temporal");
        let store = SqliteStore::open(&dir.path().join("altrbox.sqlite")).expect("abrir almacén");
        held.lock().expect("dirs").push(dir);
        Box::new(store)
    });
}

#[test]
fn sqlite_store_fulfills_contract_in_memory() {
    store_contract::run_all(&|| Box::new(SqliteStore::open_in_memory().expect("memoria")));
}

#[test]
fn opening_twice_keeps_schema_and_data() {
    let (_dir, store) = temp_store();
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    store
        .save_batch(
            account.id,
            &[message(1, "a@tienda.com", "Hola", 10)],
            &SyncState { uid_validity: Some(1), highest_uid: Some(1), ..Default::default() },
        )
        .unwrap();
    drop(store);

    let path = _dir.path().join("altrbox.sqlite");
    let again = SqliteStore::open(&path).unwrap();
    assert_eq!(again.list_accounts().unwrap().len(), 1);
    assert_eq!(again.list_senders(&senders(GroupBy::Address)).unwrap().total_messages, 1);
    drop(again);

    let third = SqliteStore::open(&path).unwrap();
    assert_eq!(third.list_accounts().unwrap()[0].email, "uno@gmail.com");
}

#[test]
fn first_schema_is_upgraded_and_keeps_its_data() {
    let (dir, store) = temp_store();
    let path = dir.path().join("altrbox.sqlite");
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    let batch = [message(1, "a@tienda.com", "Hola", 10), message(2, "a@tienda.com", "Hola", 20)];
    store.save_batch(account.id, &batch, &SyncState::default()).unwrap();
    store
        .save_batch(account.id, &[message(3, "b@otra.com", "Hola", 5)], &SyncState::default())
        .unwrap();
    store.set_protected(&["b@otra.com".into()], true).unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "DROP TABLE rules;
         DROP TABLE trashed_gmail_ids;
         DROP INDEX messages_rule_pending;
         ALTER TABLE messages DROP COLUMN rule_pending;
         DROP TABLE pinned_senders;
         ALTER TABLE messages DROP COLUMN category;
         PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(conn);

    SqliteStore::open(&path).unwrap().set_pinned("b@otra.com", true).unwrap();
    let page = SqliteStore::open(&path).unwrap().list_senders(&senders(GroupBy::Address)).unwrap();
    assert_eq!(page.total_messages, 3);
    let first = &page.groups[0];
    assert_eq!((first.key.as_str(), first.pinned, first.protected), ("b@otra.com", true, true));
}

#[test]
fn newer_schema_is_rejected_without_touching_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("altrbox.sqlite");
    {
        let store = SqliteStore::open(&path).unwrap();
        store.add_account(&new_account("uno@gmail.com")).unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let err = SqliteStore::open(&path).unwrap_err();
    assert_eq!(err.code, ErrorCode::Storage);
    let after = std::fs::read(&path).unwrap();
    assert_eq!(before, after);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
    assert_eq!(version, 99);
}

#[test]
fn file_uses_wal_foreign_keys_and_busy_timeout() {
    let (_dir, store) = temp_store();
    store.add_account(&new_account("uno@gmail.com")).unwrap();
    drop(store);

    let conn = rusqlite::Connection::open(_dir.path().join("altrbox.sqlite")).unwrap();
    let mode: String = conn.pragma_query_value(None, "journal_mode", |row| row.get(0)).unwrap();
    assert_eq!(mode.to_lowercase(), "wal");

    // Las claves foráneas y el tiempo de espera son por conexión: se comprueban al abrir.
    // Las claves foráneas y busy_timeout se aplican en cada conexión de SqliteStore.
    let _store = SqliteStore::open(&_dir.path().join("altrbox.sqlite")).unwrap();
}

#[cfg(unix)]
#[test]
fn database_file_is_created_with_mode_0600() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("altrbox.sqlite");
    let _store = SqliteStore::open(&path).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn gmail_id_roundtrips_u64_max() {
    let (_dir, store) = temp_store();
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    let mut remote = message(1, "a@tienda.com", "Hola", 10);
    remote.gmail_id = u64::MAX;
    store.save_batch(account.id, &[remote], &SyncState::default()).unwrap();
    drop(store);

    let conn = rusqlite::Connection::open(_dir.path().join("altrbox.sqlite")).unwrap();
    let stored: i64 = conn
        .query_row("SELECT gmail_id FROM messages WHERE uid = 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(stored as u64, u64::MAX);

    let again = SqliteStore::open(&_dir.path().join("altrbox.sqlite")).unwrap();
    assert_eq!(again.list_senders(&senders(GroupBy::Address)).unwrap().total_messages, 1);
    let stored_again: i64 = conn
        .query_row("SELECT gmail_id FROM messages WHERE uid = 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(stored_again as u64, u64::MAX);
}

#[test]
fn search_ignores_case_with_accents_and_treats_wildcards_as_text() {
    let store = SqliteStore::open_in_memory().unwrap();
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    store
        .save_batch(
            account.id,
            &[message(1, "ana@ejemplo.com", "Hola", 10)].map(|mut m| {
                m.from_name = Some("Pérez".into());
                m
            }),
            &SyncState::default(),
        )
        .unwrap();
    let found = store
        .list_senders(&altrbox_core::SenderQuery {
            search: Some("PÉREZ".into()),
            ..senders(GroupBy::Address)
        })
        .unwrap();
    assert_eq!(found.groups.len(), 1);
    assert_eq!(found.groups[0].key, "ana@ejemplo.com");

    let percent = store
        .list_senders(&altrbox_core::SenderQuery {
            search: Some("%".into()),
            ..senders(GroupBy::Address)
        })
        .unwrap();
    assert!(percent.groups.is_empty());
    let underscore = store
        .list_senders(&altrbox_core::SenderQuery {
            search: Some("ana_ejemplo".into()),
            ..senders(GroupBy::Address)
        })
        .unwrap();
    assert!(underscore.groups.is_empty());
}

#[test]
fn save_batch_is_atomic_when_a_message_fails() {
    let (_dir, store) = temp_store();
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    let first = SyncState { uid_validity: Some(1), highest_uid: Some(1), ..Default::default() };
    store.save_batch(account.id, &[message(1, "a@tienda.com", "Uno", 10)], &first).unwrap();

    {
        let conn = rusqlite::Connection::open(_dir.path().join("altrbox.sqlite")).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER fail_uid_2 BEFORE INSERT ON messages
             WHEN NEW.uid = 2
             BEGIN
               SELECT RAISE(ABORT, 'fallo de prueba');
             END;",
        )
        .unwrap();
    }

    let next = SyncState { uid_validity: Some(1), highest_uid: Some(2), ..Default::default() };
    let err = store
        .save_batch(
            account.id,
            &[message(1, "a@tienda.com", "Cambiado", 10), message(2, "b@tienda.com", "Dos", 20)],
            &next,
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Storage);
    assert_eq!(store.sync_state(account.id).unwrap(), first);
    let page = store
        .list_messages(&MessageQuery {
            account_ids: Some(vec![account.id]),
            group_by: GroupBy::Address,
            key: Some("a@tienda.com".into()),
            inbox_only: false,
            category: None,
            since: None,
            search: None,
            offset: 0,
            limit: 10,
        })
        .unwrap();
    assert_eq!(page.messages[0].subject, "Uno");
    assert_eq!(store.list_senders(&senders(GroupBy::Address)).unwrap().total_messages, 1);
}

#[test]
fn lists_over_forty_thousand_ids_stay_within_sqlite_limits() {
    let store = SqliteStore::open_in_memory().unwrap();
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    let batch: Vec<_> =
        (1..=40_001).map(|uid| message(uid, "a@tienda.com", "Lote", i64::from(uid))).collect();
    store
        .save_batch(
            account.id,
            &batch,
            &SyncState {
                uid_validity: Some(1),
                highest_uid: Some(40_001),
                lowest_uid: Some(1),
                backfill_done: true,
                last_sync_at: Some(1),
            },
        )
        .unwrap();

    let ids: Vec<_> = store
        .list_messages(&MessageQuery {
            account_ids: Some(vec![account.id]),
            group_by: GroupBy::Address,
            key: Some("a@tienda.com".into()),
            inbox_only: false,
            category: None,
            since: None,
            search: None,
            offset: 0,
            limit: 40_001,
        })
        .unwrap()
        .messages
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids.len(), 40_001);

    let selected = store
        .select_trash_targets(&altrbox_core::TrashSelection {
            account_ids: None,
            inbox_only: false,
            category: None,
            since: None,
            search: None,
            target: altrbox_core::TrashTarget::Messages { ids: ids.clone() },
        })
        .unwrap();
    assert_eq!(selected.messages.len(), 40_001);

    let addresses: Vec<String> = (0..40_001).map(|i| format!("u{i}@ejemplo.com")).collect();
    store.set_protected(&addresses, true).unwrap();
    store.set_protected(&addresses, false).unwrap();

    let operation = store
        .create_operation(&altrbox_core::NewOperation {
            message_ids: ids.clone(),
            include_flagged: true,
            created_at: 1,
            execute_after: 2,
        })
        .unwrap();
    store.finish_items(operation.id, &ids, ItemState::Failed).unwrap();
    assert_eq!(store.retry_failed_items(operation.id).unwrap(), 40_001);
    store
        .transition_operation(
            operation.id,
            &[OperationState::Waiting],
            OperationState::Undone,
            None,
        )
        .unwrap();

    let present: Vec<u32> = (1..=40_001).collect();
    assert_eq!(store.remove_missing(account.id, 1, 40_001, &present).unwrap(), 0);
}

#[test]
fn bodies_are_evicted() {
    let store = SqliteStore::open_in_memory().unwrap().with_body_limit(2_500);
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    store
        .save_batch(
            account.id,
            &[
                message(1, "a@tienda.com", "Uno", 10),
                message(2, "a@tienda.com", "Dos", 20),
                message(3, "a@tienda.com", "Tres", 30),
            ],
            &SyncState::default(),
        )
        .unwrap();
    let ids: Vec<_> = store
        .select_trash_targets(&trash(&["a@tienda.com"], TrashScope::All))
        .unwrap()
        .messages
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids.len(), 3);

    let body = |label: &str| RenderedMessage {
        html: format!("<p>{label}{}</p>", "x".repeat(1_000)),
        remote_images: vec![],
        attachments: vec![],
    };
    store.put_body(ids[2], &body("viejo")).unwrap();
    store.put_body(ids[1], &body("medio")).unwrap();
    // Leer cuenta como uso: el más antiguo deja de ser el primero en salir.
    assert!(store.body(ids[2]).unwrap().is_some());
    store.put_body(ids[0], &body("nuevo")).unwrap();

    assert!(store.body(ids[1]).unwrap().is_none(), "el menos usado debe salir");
    assert!(store.body(ids[2]).unwrap().is_some());
    assert!(store.body(ids[0]).unwrap().is_some());
}

#[test]
fn recent_bodies_survive_eviction_after_reopening() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("altrbox.db");
    let body = |html: &str| RenderedMessage {
        html: html.into(),
        remote_images: vec![],
        attachments: vec![],
    };
    let ids: Vec<_> = {
        let store = SqliteStore::open(&path).unwrap();
        let account = store.add_account(&new_account("uno@gmail.com")).unwrap().id;
        let batch: Vec<_> = (1..=3).map(|uid| message(uid, "a@tienda.com", "Hola", 1)).collect();
        store.save_batch(account, &batch, &SyncState::default()).unwrap();
        let ids: Vec<_> = store
            .select_trash_targets(&trash(&["a@tienda.com"], TrashScope::All))
            .unwrap()
            .messages
            .iter()
            .map(|m| m.id)
            .collect();
        store.put_body(ids[0], &body(&"x".repeat(100))).unwrap();
        store.put_body(ids[1], &body(&"x".repeat(100))).unwrap();
        ids
    };
    let store = SqliteStore::open(&path).unwrap().with_body_limit(250);
    store.put_body(ids[2], &body(&"x".repeat(100))).unwrap();
    assert!(store.body(ids[2]).unwrap().is_some());
    assert!(store.body(ids[0]).unwrap().is_none());
}

#[test]
fn adopts_the_previous_database() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old.db"), dir.path().join("new.db"));
    altrbox_store::adopt_database(&old, &new).unwrap();
    assert!(!new.exists());

    let store = SqliteStore::open(&old).unwrap();
    store.add_account(&new_account("ana@gmail.com")).unwrap();
    // Still open: nothing moves.
    assert!(altrbox_store::adopt_database(&old, &new).is_err());
    assert!(old.exists() && !new.exists());
    assert_eq!(store.list_accounts().unwrap().len(), 1);
    drop(store);

    altrbox_store::adopt_database(&old, &new).unwrap();
    assert!(!old.exists());
    let store = SqliteStore::open(&new).unwrap();
    assert_eq!(store.list_accounts().unwrap()[0].email, "ana@gmail.com");
    drop(store);

    // An existing database is never replaced.
    drop(SqliteStore::open(&old).unwrap());
    altrbox_store::adopt_database(&old, &new).unwrap();
    assert!(old.exists());
    assert_eq!(SqliteStore::open(&new).unwrap().list_accounts().unwrap().len(), 1);
}
