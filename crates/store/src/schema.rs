//! Esquema y migraciones. `PRAGMA user_version` indica la versión aplicada.

use altrbox_core::{AltrboxError, ErrorCode, Result};
use rusqlite::Connection;

use crate::storage;

pub(crate) const SCHEMA_VERSION: i32 = 4;

// AUTOINCREMENT impide reutilizar identificadores: las vistas previas y las operaciones los guardan.
const V1: &str = "
CREATE TABLE accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    email TEXT NOT NULL UNIQUE,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    status TEXT NOT NULL,
    all_mail TEXT,
    trash TEXT
);
CREATE TABLE sync_state (
    account_id INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    uid_validity INTEGER,
    highest_uid INTEGER,
    lowest_uid INTEGER,
    backfill_done INTEGER NOT NULL DEFAULT 0,
    last_sync_at INTEGER
);
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    gmail_id INTEGER NOT NULL,
    from_name TEXT,
    from_address TEXT NOT NULL,
    domain_key TEXT NOT NULL,
    subject TEXT NOT NULL,
    date INTEGER NOT NULL,
    size INTEGER NOT NULL,
    seen INTEGER NOT NULL,
    flagged INTEGER NOT NULL,
    in_inbox INTEGER NOT NULL,
    transactional INTEGER NOT NULL,
    list_unsubscribe TEXT,
    list_unsubscribe_post TEXT,
    dkim_pass INTEGER,
    UNIQUE(account_id, uid)
);
CREATE TABLE bodies (
    message_id INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    html TEXT NOT NULL,
    remote_images TEXT NOT NULL,
    attachments TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    last_used INTEGER NOT NULL
);
CREATE TABLE operations (
    id INTEGER PRIMARY KEY,
    state TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    execute_after INTEGER NOT NULL,
    total INTEGER NOT NULL,
    moved INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    skipped INTEGER NOT NULL,
    error TEXT,
    include_flagged INTEGER NOT NULL
);
CREATE TABLE operation_items (
    operation_id INTEGER NOT NULL REFERENCES operations(id) ON DELETE CASCADE,
    message_id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    state TEXT NOT NULL,
    PRIMARY KEY (operation_id, message_id)
);
CREATE TABLE unsubscribes (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    address TEXT NOT NULL,
    requested_at INTEGER NOT NULL,
    PRIMARY KEY (account_id, address)
);
CREATE TABLE protected_senders (
    address TEXT PRIMARY KEY
);
CREATE INDEX messages_address ON messages(from_address);
CREATE INDEX messages_domain ON messages(domain_key);
CREATE INDEX messages_date ON messages(date DESC, uid DESC, id DESC);
CREATE INDEX operation_items_message ON operation_items(message_id, state);
CREATE INDEX operation_items_operation ON operation_items(operation_id, state);
CREATE INDEX bodies_last_used ON bodies(last_used);
";

const V2: &str = "CREATE TABLE pinned_senders (key TEXT PRIMARY KEY);";

/// `NULL`: aún sin clasificar. Se rellena en la siguiente sincronización.
const V3: &str = "ALTER TABLE messages ADD COLUMN category TEXT;";

// Los correos del esquema anterior ya se consideran revisados.
const V4: &str = "
ALTER TABLE messages ADD COLUMN rule_pending INTEGER NOT NULL DEFAULT 0;
CREATE INDEX messages_rule_pending ON messages(account_id) WHERE rule_pending = 1;
CREATE TABLE rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    definition TEXT NOT NULL,
    applied INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE trashed_gmail_ids (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    gmail_id INTEGER NOT NULL,
    PRIMARY KEY (account_id, gmail_id)
);
";

pub(crate) fn user_version(conn: &Connection) -> Result<i32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0)).map_err(storage)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let version = user_version(conn)?;
    if version > SCHEMA_VERSION {
        return Err(AltrboxError::new(ErrorCode::Storage, "versión de esquema más nueva"));
    }
    let steps = [V1, V2, V3, V4];
    let Some(pending) = usize::try_from(version).ok().and_then(|done| steps.get(done..)) else {
        return Err(AltrboxError::new(ErrorCode::Storage, "versión de esquema desconocida"));
    };
    if pending.is_empty() {
        return Ok(());
    }
    // En una transacción: un corte a medias no deja un esquema incompleto.
    let tx = conn.unchecked_transaction().map_err(storage)?;
    for step in pending {
        tx.execute_batch(step).map_err(storage)?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(storage)?;
    tx.commit().map_err(storage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use altrbox_core::{Store, SyncState, store_contract::message};

    #[test]
    fn migrates_v3_without_queuing_existing_mail() {
        let conn = Connection::open_in_memory().unwrap();
        for schema in [V1, V2, V3] {
            conn.execute_batch(schema).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO accounts (id, email, host, port, status)
             VALUES (1, 'uno@example.test', 'imap.example.test', 993, 'active');
             INSERT INTO sync_state (account_id, highest_uid, backfill_done) VALUES (1, 12000, 1);
             WITH RECURSIVE uids(uid) AS (
                 VALUES (1) UNION ALL SELECT uid + 1 FROM uids WHERE uid < 12000
             )
             INSERT INTO messages (
                 account_id, uid, gmail_id, from_address, domain_key, subject, date, size,
                 seen, flagged, in_inbox, transactional, category
             )
             SELECT 1, uid, uid, 'a@example.test', 'example.test', 'Hola', uid, 100,
                    0, 0, 1, 0, 'promotions' FROM uids;
             INSERT INTO bodies VALUES (1, '<p>Hola</p>', '[]', '[]', 11, 1);
             PRAGMA user_version = 3;",
        )
        .unwrap();

        let store = crate::SqliteStore::from_connection(conn).unwrap();
        {
            let inner = store.inner.lock().unwrap();
            assert_eq!(user_version(&inner.conn).unwrap(), 4);
            let preserved: u32 = inner.conn.query_row(
                "SELECT COUNT(*) FROM messages
                 WHERE id = uid AND gmail_id = uid AND subject = 'Hola' AND category = 'promotions'",
                [], |row| row.get(0)
            ).unwrap();
            assert_eq!(preserved, 12_000);
        }
        assert_eq!(store.body(1).unwrap().unwrap().html, "<p>Hola</p>");
        let state: SyncState = store.sync_state(1).unwrap();
        assert!(state.backfill_done);
        assert_eq!(state.highest_uid, Some(12_000));
        assert!(store.rule_queue(1).unwrap().is_empty());
        store
            .save_batch(
                1,
                &[
                    message(1, "a@example.test", "Actualizado", 1),
                    message(12_001, "a@example.test", "Nuevo", 12_001),
                ],
                &state,
            )
            .unwrap();
        assert_eq!(store.message(1).unwrap().subject, "Actualizado");
        let queue = store.rule_queue(1).unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].uid, 12_001);
    }

    #[test]
    fn corrupt_rule_is_storage_error() {
        let store = crate::SqliteStore::open_in_memory().unwrap();
        store
            .inner
            .lock()
            .unwrap()
            .conn
            .execute("INSERT INTO rules (definition) VALUES ('{')", [])
            .unwrap();
        assert_eq!(store.list_rules().unwrap_err().code, ErrorCode::Storage);
    }
}
