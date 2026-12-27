//! Almacén SQLite. El comportamiento exigido está en `grust_core::store_contract`.

mod schema;
mod store;

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use grust_core::{ErrorCode, GrustError, Result};
use rusqlite::{Connection, OpenFlags};

pub(crate) const DEFAULT_BODY_LIMIT: u64 = 500 * 1024 * 1024;
const BUSY_TIMEOUT: Duration = Duration::from_millis(5_000);

/// Implementación de `Store` sobre SQLite.
pub struct SqliteStore {
    pub(crate) inner: Mutex<Inner>,
}

pub(crate) struct Inner {
    pub(crate) conn: Connection,
    pub(crate) body_limit: u64,
    pub(crate) body_clock: i64,
}

impl std::fmt::Debug for SqliteStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteStore").finish_non_exhaustive()
    }
}

impl SqliteStore {
    /// Abre o crea la base en `path`.
    pub fn open(path: &Path) -> Result<Self> {
        if path.exists() {
            reject_if_newer(path)?;
        } else {
            create_private_file(path)?;
        }
        let conn = Connection::open(path).map_err(storage)?;
        Self::from_connection(conn)
    }

    /// Base vacía en memoria, para pruebas.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(storage)?;
        Self::from_connection(conn)
    }

    /// Cambia el límite de `bodies`. Por defecto 500 MB.
    pub fn with_body_limit(self, bytes: u64) -> Self {
        if let Ok(mut inner) = self.inner.lock() {
            inner.body_limit = bytes;
        }
        self
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        configure(&conn)?;
        schema::migrate(&conn)?;
        // Continúa la cuenta anterior: si no, lo recién abierto parecería lo más viejo.
        let body_clock = conn
            .query_row("SELECT COALESCE(MAX(last_used), 0) FROM bodies", [], |row| row.get(0))
            .map_err(storage)?;
        Ok(Self { inner: Mutex::new(Inner { conn, body_limit: DEFAULT_BODY_LIMIT, body_clock }) })
    }
}

fn reject_if_newer(path: &Path) -> Result<()> {
    let conn =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(storage)?;
    let version = schema::user_version(&conn)?;
    if version > schema::SCHEMA_VERSION {
        return Err(GrustError::new(ErrorCode::Storage, "versión de esquema más nueva"));
    }
    Ok(())
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT).map_err(storage)?;
    conn.pragma_update(None, "foreign_keys", true).map_err(storage)?;
    conn.pragma_update(None, "journal_mode", "WAL").map_err(storage)?;
    conn.pragma_update(None, "synchronous", "NORMAL").map_err(storage)?;
    Ok(())
}

fn create_private_file(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path) {
            Ok(_) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(err) => Err(storage(err)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

pub(crate) fn storage(err: impl std::fmt::Display) -> GrustError {
    GrustError::new(ErrorCode::Storage, err.to_string())
}

pub(crate) fn not_found() -> GrustError {
    GrustError::new(ErrorCode::NotFound, "no existe")
}

pub(crate) fn locked() -> GrustError {
    GrustError::new(ErrorCode::Internal, "almacén bloqueado")
}

#[cfg(test)]
mod tests {
    use super::*;
    use grust_core::Store;

    #[test]
    fn connection_enables_foreign_keys_and_busy_timeout() {
        let store = SqliteStore::open_in_memory().unwrap();
        let inner = store.inner.lock().unwrap();
        let foreign: i64 =
            inner.conn.pragma_query_value(None, "foreign_keys", |row| row.get(0)).unwrap();
        let timeout: i64 =
            inner.conn.pragma_query_value(None, "busy_timeout", |row| row.get(0)).unwrap();
        assert_eq!(foreign, 1);
        assert!(timeout > 0);
    }

    #[test]
    fn gmail_id_is_read_back_as_u64_max() {
        let store = SqliteStore::open_in_memory().unwrap();
        let account =
            store.add_account(&grust_core::store_contract::new_account("uno@gmail.com")).unwrap();
        let mut remote = grust_core::store_contract::message(1, "a@tienda.com", "Hola", 1);
        remote.gmail_id = u64::MAX;
        store.save_batch(account.id, &[remote], &grust_core::SyncState::default()).unwrap();
        let inner = store.inner.lock().unwrap();
        let stored: i64 = inner
            .conn
            .query_row("SELECT gmail_id FROM messages WHERE uid = 1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored as u64, u64::MAX);
    }
}
