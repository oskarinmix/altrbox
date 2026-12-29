//! Esquema y migraciones. `PRAGMA user_version` indica la versión aplicada.

use grust_core::{ErrorCode, GrustError, Result};
use rusqlite::Connection;

use crate::storage;

pub(crate) const SCHEMA_VERSION: i32 = 3;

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

pub(crate) fn user_version(conn: &Connection) -> Result<i32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0)).map_err(storage)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let version = user_version(conn)?;
    if version > SCHEMA_VERSION {
        return Err(GrustError::new(ErrorCode::Storage, "versión de esquema más nueva"));
    }
    let steps = [V1, V2, V3];
    let Some(pending) = usize::try_from(version).ok().and_then(|done| steps.get(done..)) else {
        return Err(GrustError::new(ErrorCode::Storage, "versión de esquema desconocida"));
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
