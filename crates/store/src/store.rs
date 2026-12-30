//! Implementación de `Store`. Las listas visibles ocultan pendientes de operaciones activas.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use altrbox_core::{ports::Store, sender, *};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::{Inner, SqliteStore, locked, not_found, storage};

const CHUNK: usize = 400;

const HIDDEN: &str = "NOT EXISTS (
    SELECT 1 FROM operation_items oi
    INNER JOIN operations o ON o.id = oi.operation_id
    WHERE oi.message_id = m.id
      AND oi.state = 'pending'
      AND o.state IN ('waiting', 'paused', 'running')
)";

struct Visible {
    row: MessageRow,
    unsubscribe: Option<UnsubscribeHeaders>,
    domain_key: String,
}

impl SqliteStore {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Inner>> {
        self.inner.lock().map_err(|_| locked())
    }
}

impl Store for SqliteStore {
    fn add_account(&self, account: &NewAccount) -> Result<Account> {
        let inner = self.lock()?;
        let exists: bool = inner
            .conn
            .query_row("SELECT 1 FROM accounts WHERE email = ?1", [&account.email], |_| Ok(true))
            .optional()
            .map_err(storage)?
            .unwrap_or(false);
        if exists {
            return Err(AltrboxError::new(ErrorCode::AlreadyExists, "cuenta repetida"));
        }
        inner
            .conn
            .execute(
                "INSERT INTO accounts (email, host, port, status, all_mail, trash)
                 VALUES (?1, ?2, ?3, 'ok', ?4, ?5)",
                params![
                    account.email,
                    account.host,
                    account.port,
                    account.folders.all_mail,
                    account.folders.trash
                ],
            )
            .map_err(storage)?;
        let id = inner.conn.last_insert_rowid();
        inner
            .conn
            .execute("INSERT INTO sync_state (account_id) VALUES (?1)", [id])
            .map_err(storage)?;
        read_account(&inner.conn, id)
    }

    fn list_accounts(&self) -> Result<Vec<Account>> {
        let inner = self.lock()?;
        let mut stmt = inner
            .conn
            .prepare(
                "SELECT id, email, host, port, status, all_mail, trash FROM accounts ORDER BY id",
            )
            .map_err(storage)?;
        let rows = stmt.query_map([], account_from_row).map_err(storage)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(storage)
    }

    fn account(&self, id: AccountId) -> Result<Account> {
        let inner = self.lock()?;
        read_account(&inner.conn, id)
    }

    fn set_account_status(&self, id: AccountId, status: AccountStatus) -> Result<()> {
        let inner = self.lock()?;
        let changed = inner
            .conn
            .execute(
                "UPDATE accounts SET status = ?1 WHERE id = ?2",
                params![status_text(status), id],
            )
            .map_err(storage)?;
        if changed == 0 { Err(not_found()) } else { Ok(()) }
    }

    fn set_account_folders(&self, id: AccountId, folders: &MailFolders) -> Result<()> {
        let inner = self.lock()?;
        let changed = inner
            .conn
            .execute(
                "UPDATE accounts SET all_mail = ?1, trash = ?2 WHERE id = ?3",
                params![folders.all_mail, folders.trash, id],
            )
            .map_err(storage)?;
        if changed == 0 { Err(not_found()) } else { Ok(()) }
    }

    fn remove_account(&self, id: AccountId) -> Result<Vec<OperationId>> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        if !account_exists(&tx, id)? {
            return Err(not_found());
        }
        let affected = drop_account_items(&tx, id)?;
        tx.execute("DELETE FROM unsubscribes WHERE account_id = ?1", [id]).map_err(storage)?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", [id]).map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(affected)
    }

    fn sync_state(&self, id: AccountId) -> Result<SyncState> {
        let inner = self.lock()?;
        inner
            .conn
            .query_row(
                "SELECT uid_validity, highest_uid, lowest_uid, backfill_done, last_sync_at
                 FROM sync_state WHERE account_id = ?1",
                [id],
                |row| {
                    Ok(SyncState {
                        uid_validity: row.get::<_, Option<i64>>(0)?.map(|v| v as u32),
                        highest_uid: row.get::<_, Option<i64>>(1)?.map(|v| v as u32),
                        lowest_uid: row.get::<_, Option<i64>>(2)?.map(|v| v as u32),
                        backfill_done: row.get::<_, i64>(3)? != 0,
                        last_sync_at: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(storage)
            .map(|state| state.unwrap_or_default())
    }

    fn save_batch(&self, id: AccountId, batch: &[RemoteMessage], state: &SyncState) -> Result<()> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        if !account_exists(&tx, id)? {
            return Err(not_found());
        }
        {
            let mut upsert = tx
                .prepare(
                    "INSERT INTO messages (
                        account_id, uid, gmail_id, from_name, from_address, domain_key, subject,
                        date, size, seen, flagged, in_inbox, transactional,
                        list_unsubscribe, list_unsubscribe_post, dkim_pass, rule_pending
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                         ?17 AND NOT EXISTS (
                             SELECT 1 FROM trashed_gmail_ids WHERE account_id = ?1 AND gmail_id = ?3
                         ))
                     ON CONFLICT(account_id, uid) DO UPDATE SET
                        gmail_id = excluded.gmail_id,
                        from_name = excluded.from_name,
                        from_address = excluded.from_address,
                        domain_key = excluded.domain_key,
                        subject = excluded.subject,
                        date = excluded.date,
                        size = excluded.size,
                        seen = excluded.seen,
                        flagged = excluded.flagged,
                        in_inbox = excluded.in_inbox,
                        transactional = excluded.transactional,
                        list_unsubscribe = excluded.list_unsubscribe,
                        list_unsubscribe_post = excluded.list_unsubscribe_post,
                        dkim_pass = excluded.dkim_pass",
                )
                .map_err(storage)?;
            for message in batch.iter().filter(|m| !m.outgoing) {
                let address = sender::normalize_address(&message.from_address);
                let domain = sender::domain_key(&address);
                let (unsub, unsub_post, dkim) = match &message.unsubscribe {
                    Some(headers) => (
                        Some(headers.list_unsubscribe.as_str()),
                        headers.list_unsubscribe_post.as_deref(),
                        Some(i64::from(headers.dkim_pass)),
                    ),
                    None => (None, None, None),
                };
                upsert
                    .execute(params![
                        id,
                        message.uid,
                        message.gmail_id as i64,
                        message.from_name,
                        address,
                        domain,
                        message.subject,
                        message.date,
                        message.size,
                        i64::from(message.seen),
                        i64::from(message.flagged),
                        i64::from(message.in_inbox),
                        i64::from(sender::looks_transactional(&message.subject)),
                        unsub,
                        unsub_post,
                        dkim,
                        state.backfill_done
                    ])
                    .map_err(storage)?;
            }
        }
        tx.execute(
            "INSERT INTO sync_state (
                account_id, uid_validity, highest_uid, lowest_uid, backfill_done, last_sync_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id) DO UPDATE SET
                uid_validity = excluded.uid_validity,
                highest_uid = excluded.highest_uid,
                lowest_uid = excluded.lowest_uid,
                backfill_done = excluded.backfill_done,
                last_sync_at = excluded.last_sync_at",
            params![
                id,
                state.uid_validity,
                state.highest_uid,
                state.lowest_uid,
                i64::from(state.backfill_done),
                state.last_sync_at
            ],
        )
        .map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(())
    }

    fn update_flags(&self, id: AccountId, flags: &[RemoteFlags]) -> Result<u32> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let mut changed = 0;
        {
            let mut stmt = tx
                .prepare(
                    "UPDATE messages SET seen = ?1, flagged = ?2, in_inbox = ?3
                     WHERE account_id = ?4 AND uid = ?5
                       AND (seen, flagged, in_inbox) <> (?1, ?2, ?3)",
                )
                .map_err(storage)?;
            let mut remove = tx
                .prepare("DELETE FROM messages WHERE account_id = ?1 AND uid = ?2")
                .map_err(storage)?;
            for flag in flags {
                changed += if flag.outgoing {
                    remove.execute(params![id, flag.uid])
                } else {
                    stmt.execute(params![
                        i64::from(flag.seen),
                        i64::from(flag.flagged),
                        i64::from(flag.in_inbox),
                        id,
                        flag.uid
                    ])
                }
                .map_err(storage)?;
            }
        }
        tx.commit().map_err(storage)?;
        Ok(changed as u32)
    }

    fn set_categories(
        &self,
        id: AccountId,
        first: u32,
        last: u32,
        categories: &HashMap<u32, Category>,
    ) -> Result<u32> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let mut changed = 0;
        {
            let mut stmt = tx
                .prepare(
                    "SELECT id, uid, category FROM messages
                     WHERE account_id = ?1 AND uid >= ?2 AND uid <= ?3",
                )
                .map_err(storage)?;
            let rows = stmt
                .query_map(params![id, first, last], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)? as u32,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })
                .map_err(storage)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(storage)?;
            let mut update =
                tx.prepare("UPDATE messages SET category = ?1 WHERE id = ?2").map_err(storage)?;
            for (message, uid, old) in rows {
                let new = categories.get(&uid).copied().unwrap_or(Category::Primary).name();
                if old.as_deref() != Some(new) {
                    changed += update.execute(params![new, message]).map_err(storage)?;
                }
            }
        }
        tx.commit().map_err(storage)?;
        Ok(changed as u32)
    }

    fn remove_missing(&self, id: AccountId, first: u32, last: u32, present: &[u32]) -> Result<u32> {
        if first > last {
            return Ok(0);
        }
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let present: HashSet<u32> = present.iter().copied().collect();
        let mut stmt = tx
            .prepare(
                "SELECT id, uid FROM messages
                 WHERE account_id = ?1 AND uid >= ?2 AND uid <= ?3",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![id, first, last], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? as u32))
            })
            .map_err(storage)?;
        let mut remove = Vec::new();
        for row in rows {
            let (message_id, uid) = row.map_err(storage)?;
            if !present.contains(&uid) {
                remove.push(message_id);
            }
        }
        drop(stmt);
        run_for_ids(&tx, "DELETE FROM messages WHERE id IN", &remove)?;
        tx.commit().map_err(storage)?;
        Ok(remove.len() as u32)
    }

    fn reset_account(&self, id: AccountId) -> Result<Vec<OperationId>> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let affected = drop_account_items(&tx, id)?;
        tx.commit().map_err(storage)?;
        Ok(affected)
    }

    fn list_senders(&self, query: &SenderQuery) -> Result<SenderPage> {
        let inner = self.lock()?;
        let visible = load_visible(
            &inner.conn,
            query.account_ids.as_deref(),
            query.inbox_only,
            query.category,
            query.since,
        )?;
        let marks = Marks {
            protected: load_protected(&inner.conn)?,
            pinned: load_set(&inner.conn, "SELECT key FROM pinned_senders")?,
        };
        let unsubscribed = load_unsubscribes(&inner.conn)?;
        drop(inner);
        let group = |by| sorted_groups(&visible, &marks, &unsubscribed, query, by);
        let mut groups = group(query.group_by);
        if query.suggested {
            groups.retain(sender::is_suggestion);
        }
        if let Some(text) =
            query.search.as_ref().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty())
        {
            groups.retain(|g| {
                g.name.as_ref().is_some_and(|n| n.to_lowercase().contains(&text))
                    || g.addresses.iter().any(|a| a.contains(&text))
            });
        }
        let (total_groups, total_messages) =
            (groups.len() as u32, groups.iter().map(|g| g.count).sum());
        let mut groups = page(groups, query.offset, query.limit);
        if query.group_by == GroupBy::Domain {
            sender::nest_addresses(&mut groups, group(GroupBy::Address));
        }
        Ok(SenderPage { groups, total_groups, total_messages })
    }

    fn list_messages(&self, query: &MessageQuery) -> Result<MessagePage> {
        let inner = self.lock()?;
        let visible = load_visible(
            &inner.conn,
            query.account_ids.as_deref(),
            query.inbox_only,
            query.category,
            query.since,
        )?;
        let found = sender::message_filter(query.search.as_ref());
        let rows: Vec<_> = visible
            .into_iter()
            .filter(|m| query.key.as_ref().is_none_or(|key| group_key(m, query.group_by) == *key))
            .filter(|m| found(&m.row))
            .map(|m| m.row)
            .collect();
        Ok(MessagePage {
            total: rows.len() as u32,
            messages: page(rows, query.offset, query.limit),
        })
    }

    fn message(&self, id: MessageId) -> Result<MessageRow> {
        let inner = self.lock()?;
        inner
            .conn
            .query_row(
                "SELECT id, account_id, uid, from_address, from_name, subject, date, size,
                        seen, flagged, in_inbox, transactional
                 FROM messages WHERE id = ?1",
                [id],
                message_from_row,
            )
            .optional()
            .map_err(storage)?
            .ok_or_else(not_found)
    }

    fn set_seen(&self, ids: &[MessageId], seen: bool) -> Result<()> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let seen = u8::from(seen);
        run_for_ids(&tx, &format!("UPDATE messages SET seen = {seen} WHERE id IN"), ids)?;
        tx.commit().map_err(storage)
    }

    fn body(&self, id: MessageId) -> Result<Option<RenderedMessage>> {
        let mut inner = self.lock()?;
        let stored: Option<(String, String, String)> = inner
            .conn
            .query_row(
                "SELECT html, remote_images, attachments FROM bodies WHERE message_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(storage)?;
        let Some((html, images, attachments)) = stored else { return Ok(None) };
        inner.body_clock += 1;
        inner
            .conn
            .execute(
                "UPDATE bodies SET last_used = ?1 WHERE message_id = ?2",
                params![inner.body_clock, id],
            )
            .map_err(storage)?;
        Ok(Some(RenderedMessage {
            html,
            remote_images: serde_json::from_str(&images).map_err(storage)?,
            attachments: serde_json::from_str(&attachments).map_err(storage)?,
        }))
    }

    fn put_body(&self, id: MessageId, body: &RenderedMessage) -> Result<()> {
        let mut inner = self.lock()?;
        let images = serde_json::to_string(&body.remote_images).map_err(storage)?;
        let attachments = serde_json::to_string(&body.attachments).map_err(storage)?;
        let size = (body.html.len() + images.len() + attachments.len()) as u64;
        inner.body_clock += 1;
        inner
            .conn
            .execute(
                "INSERT INTO bodies (message_id, html, remote_images, attachments, size_bytes, last_used)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(message_id) DO UPDATE SET
                    html = excluded.html,
                    remote_images = excluded.remote_images,
                    attachments = excluded.attachments,
                    size_bytes = excluded.size_bytes,
                    last_used = excluded.last_used",
                params![id, body.html, images, attachments, size as i64, inner.body_clock],
            )
            .map_err(storage)?;
        evict_bodies(&inner.conn, inner.body_limit)?;
        Ok(())
    }

    fn select_trash_targets(&self, selection: &TrashSelection) -> Result<TrashTargets> {
        let inner = self.lock()?;
        let visible = load_visible(
            &inner.conn,
            selection.account_ids.as_deref(),
            selection.inbox_only,
            selection.category,
            selection.since,
        )?;
        let protected = load_protected(&inner.conn)?;
        let mut out = TrashTargets::default();
        let mut seen_per_key: HashMap<String, u32> = HashMap::new();
        let wanted_ids: Option<HashSet<MessageId>> = match &selection.target {
            TrashTarget::Messages { ids } => Some(ids.iter().copied().collect()),
            TrashTarget::Senders { .. } => None,
        };
        let found = sender::message_filter(selection.search.as_ref());
        for message in visible.into_iter().filter(|m| found(&m.row)) {
            let chosen = match &selection.target {
                TrashTarget::Messages { .. } => {
                    wanted_ids.as_ref().is_some_and(|ids| ids.contains(&message.row.id))
                }
                TrashTarget::Senders { group_by, keys, scope, .. } => {
                    let key = group_key(&message, *group_by);
                    keys.contains(&key) && {
                        let seen = seen_per_key.entry(key).or_default();
                        *seen += 1;
                        match scope {
                            TrashScope::All => true,
                            TrashScope::KeepLatest { count } => *seen > *count,
                            TrashScope::OlderThan { date } => message.row.date < *date,
                        }
                    }
                }
            };
            if !chosen {
            } else if protected.contains(&message.row.address) {
                out.skipped_protected += 1;
            } else if message.row.flagged && !selection.includes_flagged() {
                out.skipped_flagged += 1;
            } else {
                out.messages.push(message.row);
            }
        }
        Ok(out)
    }

    fn create_operation(&self, operation: &NewOperation) -> Result<Operation> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let mut items = Vec::with_capacity(operation.message_ids.len());
        for chunk in operation.message_ids.chunks(CHUNK) {
            let found = load_message_refs(&tx, chunk)?;
            for id in chunk {
                let Some((account_id, uid)) = found.get(id) else { return Err(not_found()) };
                items.push((*id, *account_id, *uid));
            }
        }
        tx.execute(
            "INSERT INTO operations (
                state, created_at, execute_after, total, moved, failed, skipped, error, include_flagged
             ) VALUES ('waiting', ?1, ?2, ?3, 0, 0, 0, NULL, ?4)",
            params![
                operation.created_at,
                operation.execute_after,
                items.len() as i64,
                i64::from(operation.include_flagged)
            ],
        )
        .map_err(storage)?;
        let id = tx.last_insert_rowid();
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO operation_items (operation_id, message_id, account_id, uid, state)
                     VALUES (?1, ?2, ?3, ?4, 'pending')",
                )
                .map_err(storage)?;
            for (message_id, account_id, uid) in &items {
                stmt.execute(params![id, message_id, account_id, uid]).map_err(storage)?;
            }
        }
        tx.commit().map_err(storage)?;
        Ok(Operation {
            id,
            state: OperationState::Waiting,
            created_at: operation.created_at,
            execute_after: operation.execute_after,
            total: items.len() as u32,
            moved: 0,
            failed: 0,
            skipped: 0,
            error: None,
        })
    }

    fn operation(&self, id: OperationId) -> Result<Operation> {
        let inner = self.lock()?;
        read_operation(&inner.conn, id)
    }

    fn list_operations(&self, states: &[OperationState]) -> Result<Vec<Operation>> {
        if states.is_empty() {
            return Ok(vec![]);
        }
        let inner = self.lock()?;
        let mut stmt = inner
            .conn
            .prepare(
                "SELECT id, state, created_at, execute_after, total, moved, failed, skipped, error
                 FROM operations ORDER BY id",
            )
            .map_err(storage)?;
        let rows = stmt.query_map([], operation_from_row).map_err(storage)?;
        let mut out = Vec::new();
        for row in rows {
            let operation = row.map_err(storage)?;
            if states.contains(&operation.state) {
                out.push(operation);
            }
        }
        Ok(out)
    }

    fn transition_operation(
        &self,
        id: OperationId,
        from: &[OperationState],
        to: OperationState,
        error: Option<&str>,
    ) -> Result<bool> {
        let inner = self.lock()?;
        let current = read_operation(&inner.conn, id)?;
        if !from.contains(&current.state) {
            return Ok(false);
        }
        inner
            .conn
            .execute(
                "UPDATE operations SET state = ?1, error = ?2 WHERE id = ?3",
                params![state_text(to), error, id],
            )
            .map_err(storage)?;
        Ok(true)
    }

    fn pending_items(&self, id: OperationId) -> Result<Vec<OperationItem>> {
        let inner = self.lock()?;
        read_operation(&inner.conn, id)?;
        let mut stmt = inner
            .conn
            .prepare(
                "SELECT message_id, account_id, uid, state FROM operation_items
                 WHERE operation_id = ?1 AND state = 'pending' ORDER BY message_id",
            )
            .map_err(storage)?;
        let rows = stmt.query_map([id], item_from_row).map_err(storage)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(storage)
    }

    fn finish_items(&self, id: OperationId, ids: &[MessageId], state: ItemState) -> Result<()> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        read_operation(&tx, id)?;
        for chunk in ids.chunks(CHUNK) {
            update_item_states(&tx, id, chunk, item_text(state))?;
        }
        recount(&tx, id)?;
        if state == ItemState::Moved {
            run_for_ids(
                &tx,
                "INSERT OR IGNORE INTO trashed_gmail_ids (account_id, gmail_id)
                 SELECT account_id, gmail_id FROM messages WHERE id IN",
                ids,
            )?;
            run_for_ids(&tx, "DELETE FROM messages WHERE id IN", ids)?;
        }
        tx.commit().map_err(storage)?;
        Ok(())
    }

    fn skip_ineligible_items(&self, id: OperationId) -> Result<u32> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let include_flagged: bool = tx
            .query_row("SELECT include_flagged FROM operations WHERE id = ?1", [id], |row| {
                Ok(row.get::<_, i64>(0)? != 0)
            })
            .optional()
            .map_err(storage)?
            .ok_or_else(not_found)?;
        let skipped = tx
            .execute(
                "UPDATE operation_items SET state = 'skipped'
                 WHERE operation_id = ?1 AND state = 'pending' AND EXISTS (
                    SELECT 1 FROM messages m WHERE m.id = operation_items.message_id AND (
                        (m.flagged = 1 AND ?2 = 0)
                        OR m.from_address IN (SELECT address FROM protected_senders)
                    )
                 )",
                params![id, i64::from(include_flagged)],
            )
            .map_err(storage)? as u32;
        recount(&tx, id)?;
        tx.commit().map_err(storage)?;
        Ok(skipped)
    }

    fn retry_failed_items(&self, id: OperationId) -> Result<u32> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        read_operation(&tx, id)?;
        let retried = tx
            .execute(
                "UPDATE operation_items SET state = 'pending'
                 WHERE operation_id = ?1 AND state = 'failed'",
                [id],
            )
            .map_err(storage)? as u32;
        recount(&tx, id)?;
        tx.commit().map_err(storage)?;
        Ok(retried)
    }

    fn unsubscribe_sources(
        &self,
        account_ids: Option<&[AccountId]>,
        group_by: GroupBy,
        keys: &[String],
    ) -> Result<Vec<UnsubscribeSource>> {
        let inner = self.lock()?;
        let visible = load_visible(&inner.conn, account_ids, false, None, None)?;
        let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();
        let mut found: BTreeMap<(AccountId, String), UnsubscribeSource> = BTreeMap::new();
        for message in visible {
            let Some(headers) = message.unsubscribe.clone() else { continue };
            if wanted.contains(group_key(&message, group_by).as_str()) {
                found.entry((message.row.account_id, message.row.address.clone())).or_insert_with(
                    || UnsubscribeSource {
                        account_id: message.row.account_id,
                        address: message.row.address.clone(),
                        name: message.row.name.clone(),
                        headers,
                    },
                );
            }
        }
        Ok(found.into_values().collect())
    }

    fn record_unsubscribe(&self, result: &UnsubscribeResult, at: i64) -> Result<()> {
        if result.outcome != UnsubscribeOutcome::Requested {
            return Ok(());
        }
        let inner = self.lock()?;
        inner
            .conn
            .execute(
                "INSERT INTO unsubscribes (account_id, address, requested_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(account_id, address) DO UPDATE SET requested_at = excluded.requested_at",
                params![result.account_id, result.address, at],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn set_protected(&self, addresses: &[String], protected: bool) -> Result<()> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        if protected {
            let mut stmt = tx
                .prepare("INSERT OR IGNORE INTO protected_senders (address) VALUES (?1)")
                .map_err(storage)?;
            for address in addresses {
                stmt.execute([address]).map_err(storage)?;
            }
        } else {
            for chunk in addresses.chunks(CHUNK) {
                let placeholders = placeholders(chunk.len());
                let sql =
                    format!("DELETE FROM protected_senders WHERE address IN ({placeholders})");
                tx.execute(&sql, params_from_iter(chunk.iter())).map_err(storage)?;
            }
        }
        tx.commit().map_err(storage)?;
        Ok(())
    }

    fn set_pinned(&self, key: &str, pinned: bool) -> Result<()> {
        let sql = if pinned {
            "INSERT OR IGNORE INTO pinned_senders (key) VALUES (?1)"
        } else {
            "DELETE FROM pinned_senders WHERE key = ?1"
        };
        self.lock()?.conn.execute(sql, [key]).map_err(storage)?;
        Ok(())
    }

    fn count_messages(&self, scopes: &[MailScope]) -> Result<Vec<u32>> {
        let inner = self.lock()?;
        let mut stmt = inner
            .conn
            .prepare(&format!(
                "SELECT COUNT(*) FROM messages m
             WHERE m.date >= ?1 AND (?2 IS NULL OR m.category = ?2)
               AND (?3 = 0 OR m.in_inbox = 1)
               AND (?4 IS NULL OR m.account_id IN (SELECT value FROM json_each(?4)))
               AND {HIDDEN}"
            ))
            .map_err(storage)?;
        scopes
            .iter()
            .map(|scope| {
                let accounts = scope
                    .account_ids
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(storage)?;
                stmt.query_row(
                    params![
                        scope.since.unwrap_or(i64::MIN),
                        scope.category.map(Category::name),
                        scope.inbox_only,
                        accounts
                    ],
                    |row| row.get(0),
                )
                .map_err(storage)
            })
            .collect()
    }

    fn set_in_inbox(&self, ids: &[MessageId], in_inbox: bool) -> Result<()> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        let in_inbox = u8::from(in_inbox);
        run_for_ids(&tx, &format!("UPDATE messages SET in_inbox = {in_inbox} WHERE id IN"), ids)?;
        tx.commit().map_err(storage)
    }

    fn list_rules(&self) -> Result<Vec<Rule>> {
        let inner = self.lock()?;
        let mut stmt = inner
            .conn
            .prepare("SELECT id, definition, applied FROM rules ORDER BY id")
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)))
            .map_err(storage)?;
        rows.map(|row| {
            let (id, definition, applied) = row.map_err(storage)?;
            let draft = serde_json::from_str(&definition)
                .map_err(|_| storage("definición de regla ilegible"))?;
            Ok(Rule { id, applied, draft })
        })
        .collect()
    }

    fn save_rule(&self, id: Option<RuleId>, draft: &RuleDraft) -> Result<Rule> {
        let inner = self.lock()?;
        let definition = serde_json::to_string(draft).map_err(storage)?;
        let (id, applied) = match id {
            Some(id) => {
                let applied = inner
                    .conn
                    .query_row(
                        "UPDATE rules SET definition = ?1 WHERE id = ?2 RETURNING applied",
                        params![definition, id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(storage)?
                    .ok_or_else(not_found)?;
                (id, applied)
            }
            None => {
                inner
                    .conn
                    .execute("INSERT INTO rules (definition) VALUES (?1)", [definition])
                    .map_err(storage)?;
                (inner.conn.last_insert_rowid(), 0)
            }
        };
        Ok(Rule { id, applied, draft: draft.clone() })
    }

    fn delete_rule(&self, id: RuleId) -> Result<()> {
        self.lock()?.conn.execute("DELETE FROM rules WHERE id = ?1", [id]).map_err(storage)?;
        Ok(())
    }

    fn rule_queue(&self, id: AccountId) -> Result<Vec<MessageRow>> {
        let inner = self.lock()?;
        let mut stmt = inner
            .conn
            .prepare(&format!(
                "SELECT m.id, m.account_id, m.uid, m.from_address, m.from_name, m.subject, m.date,
                    m.size, m.seen, m.flagged, m.in_inbox, m.transactional
             FROM messages m
             WHERE m.account_id = ?1 AND m.rule_pending = 1 AND {HIDDEN}
             ORDER BY m.date DESC, m.uid DESC, m.id DESC"
            ))
            .map_err(storage)?;
        let rows = stmt.query_map([id], message_from_row).map_err(storage)?;
        rows.collect::<rusqlite::Result<_>>().map_err(storage)
    }

    fn finish_rules(&self, ids: &[MessageId], applied: &[(RuleId, u32)]) -> Result<()> {
        let mut inner = self.lock()?;
        let tx = inner.conn.transaction().map_err(storage)?;
        run_for_ids(&tx, "UPDATE messages SET rule_pending = 0 WHERE id IN", ids)?;
        {
            let mut stmt = tx
                .prepare("UPDATE rules SET applied = applied + ?1 WHERE id = ?2")
                .map_err(storage)?;
            for (id, count) in applied {
                stmt.execute(params![count, id]).map_err(storage)?;
            }
        }
        tx.commit().map_err(storage)
    }
}

/// Lo que el usuario marcó en los remitentes.
struct Marks {
    protected: BTreeSet<String>,
    pinned: BTreeSet<String>,
}

/// Sin aplicar la búsqueda.
fn sorted_groups(
    visible: &[Visible],
    marks: &Marks,
    unsubscribed: &HashMap<(AccountId, String), i64>,
    query: &SenderQuery,
    by: GroupBy,
) -> Vec<SenderGroup> {
    let mut groups: BTreeMap<String, SenderGroup> = BTreeMap::new();
    for message in visible {
        let key = group_key(message, by);
        let group = groups.entry(key.clone()).or_insert_with(|| SenderGroup {
            pinned: marks.pinned.contains(&key),
            key,
            name: message.row.name.clone(),
            addresses: vec![],
            count: 0,
            unread: 0,
            size_bytes: 0,
            last_date: message.row.date,
            can_unsubscribe: false,
            transactional: false,
            protected: false,
            unsubscribe_requested_at: None,
            per_account: vec![],
            subgroups: vec![],
        });
        group.count += 1;
        group.unread += u32::from(!message.row.seen);
        group.size_bytes += u64::from(message.row.size);
        group.can_unsubscribe |= message.unsubscribe.is_some();
        group.transactional |= message.row.transactional;
        group.protected |= marks.protected.contains(&message.row.address);
        group.unsubscribe_requested_at = group
            .unsubscribe_requested_at
            .max(unsubscribed.get(&(message.row.account_id, message.row.address.clone())).copied());
        if let Err(at) = group.addresses.binary_search(&message.row.address) {
            group.addresses.insert(at, message.row.address.clone());
        }
        match group.per_account.binary_search_by_key(&message.row.account_id, |a| a.account_id) {
            Ok(at) => group.per_account[at].count += 1,
            Err(at) => group
                .per_account
                .insert(at, AccountCount { account_id: message.row.account_id, count: 1 }),
        }
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by(|a, b| {
        let name = |g: &SenderGroup| g.name.as_ref().unwrap_or(&g.key).to_lowercase();
        let order = match query.sort {
            SenderSort::Count => a.count.cmp(&b.count),
            SenderSort::Size => a.size_bytes.cmp(&b.size_bytes),
            SenderSort::LastDate => a.last_date.cmp(&b.last_date),
            SenderSort::Name => name(a).cmp(&name(b)),
        };
        let order = if query.descending { order.reverse() } else { order };
        b.pinned.cmp(&a.pinned).then(order).then_with(|| a.key.cmp(&b.key))
    });
    groups
}

fn load_visible(
    conn: &Connection,
    accounts: Option<&[AccountId]>,
    inbox_only: bool,
    category: Option<Category>,
    since: Option<i64>,
) -> Result<Vec<Visible>> {
    let sql = format!(
        "SELECT m.id, m.account_id, m.uid, m.from_address, m.from_name, m.subject, m.date, m.size,
                m.seen, m.flagged, m.in_inbox, m.transactional,
                m.list_unsubscribe, m.list_unsubscribe_post, m.dkim_pass, m.domain_key
         FROM messages m
         WHERE {HIDDEN}
           AND (?1 = 0 OR m.in_inbox = 1)
           AND m.date >= ?2
           AND (?3 IS NULL OR m.category = ?3)
         ORDER BY m.date DESC, m.uid DESC, m.id DESC"
    );
    let mut stmt = conn.prepare(&sql).map_err(storage)?;
    let rows = stmt
        .query_map(
            params![i64::from(inbox_only), since.unwrap_or(i64::MIN), category.map(Category::name)],
            |row| {
                let unsubscribe = match row.get::<_, Option<String>>(12)? {
                    Some(list_unsubscribe) => Some(UnsubscribeHeaders {
                        list_unsubscribe,
                        list_unsubscribe_post: row.get(13)?,
                        dkim_pass: row.get::<_, Option<i64>>(14)?.unwrap_or(0) != 0,
                    }),
                    None => None,
                };
                Ok(Visible { row: message_from_row(row)?, unsubscribe, domain_key: row.get(15)? })
            },
        )
        .map_err(storage)?;
    let mut out = Vec::new();
    for row in rows {
        let message = row.map_err(storage)?;
        if in_accounts(accounts, message.row.account_id) {
            out.push(message);
        }
    }
    Ok(out)
}

fn load_protected(conn: &Connection) -> Result<BTreeSet<String>> {
    load_set(conn, "SELECT address FROM protected_senders")
}

fn load_set(conn: &Connection, sql: &str) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare(sql).map_err(storage)?;
    let rows = stmt.query_map([], |row| row.get(0)).map_err(storage)?;
    rows.collect::<rusqlite::Result<BTreeSet<_>>>().map_err(storage)
}

fn load_unsubscribes(conn: &Connection) -> Result<HashMap<(AccountId, String), i64>> {
    let mut stmt = conn
        .prepare("SELECT account_id, address, requested_at FROM unsubscribes")
        .map_err(storage)?;
    let rows =
        stmt.query_map([], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?))).map_err(storage)?;
    rows.collect::<rusqlite::Result<HashMap<_, _>>>().map_err(storage)
}

fn load_message_refs(
    conn: &Connection,
    ids: &[MessageId],
) -> Result<HashMap<MessageId, (AccountId, u32)>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let sql = format!(
        "SELECT id, account_id, uid FROM messages WHERE id IN ({})",
        placeholders(ids.len())
    );
    let mut stmt = conn.prepare(&sql).map_err(storage)?;
    let rows = stmt
        .query_map(params_from_iter(ids.iter()), |row| {
            Ok((row.get::<_, i64>(0)?, (row.get(1)?, row.get::<_, i64>(2)? as u32)))
        })
        .map_err(storage)?;
    rows.collect::<rusqlite::Result<HashMap<_, _>>>().map_err(storage)
}

fn drop_account_items(conn: &Connection, account: AccountId) -> Result<Vec<OperationId>> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT o.id FROM operations o
             INNER JOIN operation_items i ON i.operation_id = o.id
             WHERE o.state IN ('waiting', 'paused', 'running')
               AND i.account_id = ?1 AND i.state = 'pending'",
        )
        .map_err(storage)?;
    let affected: Vec<OperationId> = stmt
        .query_map([account], |row| row.get(0))
        .map_err(storage)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(storage)?;
    drop(stmt);
    conn.execute(
        "UPDATE operation_items SET state = 'skipped'
         WHERE account_id = ?1 AND state = 'pending'
           AND operation_id IN (
             SELECT id FROM operations WHERE state IN ('waiting', 'paused', 'running')
           )",
        [account],
    )
    .map_err(storage)?;
    for id in &affected {
        let pending: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM operation_items WHERE operation_id = ?1 AND state = 'pending'",
                [id],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if pending == 0 {
            conn.execute("UPDATE operations SET state = 'cancelled' WHERE id = ?1", [id])
                .map_err(storage)?;
        }
        recount(conn, *id)?;
    }
    conn.execute("DELETE FROM messages WHERE account_id = ?1", [account]).map_err(storage)?;
    conn.execute("DELETE FROM sync_state WHERE account_id = ?1", [account]).map_err(storage)?;
    Ok(affected)
}

fn evict_bodies(conn: &Connection, limit: u64) -> Result<()> {
    loop {
        let total: i64 = conn
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM bodies", [], |row| row.get(0))
            .map_err(storage)?;
        if (total as u64) <= limit {
            return Ok(());
        }
        let oldest: Option<i64> = conn
            .query_row(
                "SELECT message_id FROM bodies ORDER BY last_used ASC, message_id ASC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        let Some(id) = oldest else { return Ok(()) };
        conn.execute("DELETE FROM bodies WHERE message_id = ?1", [id]).map_err(storage)?;
    }
}

fn recount(conn: &Connection, id: OperationId) -> Result<()> {
    conn.execute(
        "UPDATE operations SET
            moved = (SELECT COUNT(*) FROM operation_items WHERE operation_id = ?1 AND state = 'moved'),
            failed = (SELECT COUNT(*) FROM operation_items WHERE operation_id = ?1 AND state = 'failed'),
            skipped = (SELECT COUNT(*) FROM operation_items WHERE operation_id = ?1 AND state = 'skipped')
         WHERE id = ?1",
        [id],
    )
    .map_err(storage)?;
    Ok(())
}

fn update_item_states(
    conn: &Connection,
    operation: OperationId,
    ids: &[MessageId],
    state: &str,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "UPDATE operation_items SET state = ?1
         WHERE operation_id = ?2 AND message_id IN ({})",
        placeholders(ids.len())
    );
    let mut params: Vec<rusqlite::types::Value> = Vec::with_capacity(ids.len() + 2);
    params.push(state.to_owned().into());
    params.push(operation.into());
    params.extend(ids.iter().copied().map(Into::into));
    conn.execute(&sql, params_from_iter(params)).map_err(storage)?;
    Ok(())
}

fn run_for_ids(conn: &Connection, prefix: &str, ids: &[i64]) -> Result<()> {
    for chunk in ids.chunks(CHUNK) {
        if chunk.is_empty() {
            continue;
        }
        let sql = format!("{prefix} ({})", placeholders(chunk.len()));
        conn.execute(&sql, params_from_iter(chunk.iter())).map_err(storage)?;
    }
    Ok(())
}

fn read_account(conn: &Connection, id: AccountId) -> Result<Account> {
    conn.query_row(
        "SELECT id, email, host, port, status, all_mail, trash FROM accounts WHERE id = ?1",
        [id],
        account_from_row,
    )
    .optional()
    .map_err(storage)?
    .ok_or_else(not_found)
}

fn read_operation(conn: &Connection, id: OperationId) -> Result<Operation> {
    conn.query_row(
        "SELECT id, state, created_at, execute_after, total, moved, failed, skipped, error
         FROM operations WHERE id = ?1",
        [id],
        operation_from_row,
    )
    .optional()
    .map_err(storage)?
    .ok_or_else(not_found)
}

fn account_exists(conn: &Connection, id: AccountId) -> Result<bool> {
    conn.query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(true))
        .optional()
        .map_err(storage)
        .map(|found| found.unwrap_or(false))
}

fn account_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    let all_mail: Option<String> = row.get(5)?;
    let trash: Option<String> = row.get(6)?;
    Ok(Account {
        id: row.get(0)?,
        email: row.get(1)?,
        host: row.get(2)?,
        port: row.get::<_, i64>(3)? as u16,
        status: parse_status(&row.get::<_, String>(4)?),
        folders: match (all_mail, trash) {
            (Some(all_mail), Some(trash)) => Some(MailFolders { all_mail, trash }),
            _ => None,
        },
    })
}

fn message_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRow> {
    Ok(MessageRow {
        id: row.get(0)?,
        account_id: row.get(1)?,
        uid: row.get::<_, i64>(2)? as u32,
        address: row.get(3)?,
        name: row.get(4)?,
        subject: row.get(5)?,
        date: row.get(6)?,
        size: row.get::<_, i64>(7)? as u32,
        seen: row.get::<_, i64>(8)? != 0,
        flagged: row.get::<_, i64>(9)? != 0,
        in_inbox: row.get::<_, i64>(10)? != 0,
        transactional: row.get::<_, i64>(11)? != 0,
    })
}

fn operation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Operation> {
    Ok(Operation {
        id: row.get(0)?,
        state: parse_state(&row.get::<_, String>(1)?),
        created_at: row.get(2)?,
        execute_after: row.get(3)?,
        total: row.get::<_, i64>(4)? as u32,
        moved: row.get::<_, i64>(5)? as u32,
        failed: row.get::<_, i64>(6)? as u32,
        skipped: row.get::<_, i64>(7)? as u32,
        error: row.get(8)?,
    })
}

fn item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OperationItem> {
    Ok(OperationItem {
        message_id: row.get(0)?,
        account_id: row.get(1)?,
        uid: row.get::<_, i64>(2)? as u32,
        state: parse_item(&row.get::<_, String>(3)?),
    })
}

fn group_key(message: &Visible, group_by: GroupBy) -> String {
    match group_by {
        GroupBy::Address => message.row.address.clone(),
        GroupBy::Domain => message.domain_key.clone(),
    }
}

fn in_accounts(accounts: Option<&[AccountId]>, id: AccountId) -> bool {
    accounts.is_none_or(|ids| ids.contains(&id))
}

fn page<T>(items: Vec<T>, offset: u32, limit: u32) -> Vec<T> {
    items.into_iter().skip(offset as usize).take(limit as usize).collect()
}

fn placeholders(count: usize) -> String {
    std::iter::repeat_n("?", count).collect::<Vec<_>>().join(",")
}

fn status_text(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Ok => "ok",
        AccountStatus::NeedsReconnect => "needs_reconnect",
    }
}

fn parse_status(value: &str) -> AccountStatus {
    match value {
        "needs_reconnect" => AccountStatus::NeedsReconnect,
        _ => AccountStatus::Ok,
    }
}

fn state_text(state: OperationState) -> &'static str {
    match state {
        OperationState::Waiting => "waiting",
        OperationState::Paused => "paused",
        OperationState::Running => "running",
        OperationState::Done => "done",
        OperationState::Partial => "partial",
        OperationState::Failed => "failed",
        OperationState::Undone => "undone",
        OperationState::Cancelled => "cancelled",
    }
}

fn parse_state(value: &str) -> OperationState {
    match value {
        "paused" => OperationState::Paused,
        "running" => OperationState::Running,
        "done" => OperationState::Done,
        "partial" => OperationState::Partial,
        "failed" => OperationState::Failed,
        "undone" => OperationState::Undone,
        "cancelled" => OperationState::Cancelled,
        _ => OperationState::Waiting,
    }
}

fn item_text(state: ItemState) -> &'static str {
    match state {
        ItemState::Pending => "pending",
        ItemState::Moved => "moved",
        ItemState::Failed => "failed",
        ItemState::Skipped => "skipped",
    }
}

fn parse_item(value: &str) -> ItemState {
    match value {
        "moved" => ItemState::Moved,
        "failed" => ItemState::Failed,
        "skipped" => ItemState::Skipped,
        _ => ItemState::Pending,
    }
}
