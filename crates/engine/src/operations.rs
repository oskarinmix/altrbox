use std::collections::{BTreeSet, HashSet};

use super::*;
use OperationState::*;

/// Las que aún interesan a la interfaz.
const OPEN: &[OperationState] = &[Waiting, Paused, Running, Partial, Failed];

impl Engine {
    pub(super) async fn recover_operations(&self) -> Result<()> {
        let operations = self.store(|store| store.list_operations(&[Waiting, Running])).await?;
        for operation in &operations {
            if operation.state == Waiting {
                self.transition(operation.id, &[Waiting], Paused, None).await?;
                self.publish_operations(vec![operation.id]).await?;
            }
        }
        for operation in operations.into_iter().filter(|operation| operation.state == Running) {
            self.schedule_operation(operation.id, None);
        }
        Ok(())
    }

    pub async fn list_operations(&self) -> Result<Vec<Operation>> {
        self.store(|store| store.list_operations(OPEN)).await
    }

    async fn operation(&self, id: OperationId) -> Result<Operation> {
        self.store(move |store| store.operation(id)).await
    }

    pub(super) fn publish_operation(&self, operation: Operation) {
        self.emit(EngineEvent::OperationChanged { operation });
        self.emit(EngineEvent::SendersChanged);
    }

    pub(super) async fn publish_operations(&self, ids: Vec<OperationId>) -> Result<()> {
        for id in ids {
            self.publish_operation(self.operation(id).await?);
        }
        Ok(())
    }

    async fn transition(
        &self,
        id: OperationId,
        from: &'static [OperationState],
        to: OperationState,
        code: Option<&'static str>,
    ) -> Result<bool> {
        self.store(move |store| store.transition_operation(id, from, to, code)).await
    }

    pub async fn undo_operation(&self, id: OperationId) -> Result<Operation> {
        let mut queue = self.inner.queue.lock().await;
        let operation = self.operation(id).await?;
        let from = match operation.state {
            Paused => &[Paused][..],
            Waiting if queue.get(&id).is_some_and(|deadline| Instant::now() < *deadline) => {
                &[Waiting][..]
            }
            _ => return Err(invalid_state()),
        };
        if !self.transition(id, from, Undone, None).await? {
            return Err(invalid_state());
        }
        queue.remove(&id);
        let operation = self.operation(id).await?;
        self.publish_operation(operation.clone());
        Ok(operation)
    }

    pub async fn resume_operation(&self, id: OperationId) -> Result<Operation> {
        let _queue = self.inner.queue.lock().await;
        let operation = self
            .store(move |store| {
                let operation = store.operation(id)?;
                if !matches!(operation.state, Paused | Partial | Failed) {
                    return Err(invalid_state());
                }
                store.retry_failed_items(id)?;
                if !store.transition_operation(
                    id,
                    &[Paused, Partial, Failed],
                    Running,
                    operation.error.as_deref(),
                )? {
                    return Err(invalid_state());
                }
                store.operation(id)
            })
            .await?;
        self.publish_operation(operation.clone());
        self.schedule_operation(id, None);
        Ok(operation)
    }

    pub(super) fn schedule_operation(&self, id: OperationId, deadline: Option<Instant>) {
        self.launch(move |engine| async move {
            let result = async {
                if let Some(deadline) = deadline {
                    if !engine.sleep_until(deadline).await {
                        return Ok(());
                    }
                    let mut queue = engine.inner.queue.lock().await;
                    queue.remove(&id);
                    if engine.stopped() || !engine.transition(id, &[Waiting], Running, None).await?
                    {
                        return Ok(());
                    }
                    engine.publish_operations(vec![id]).await?;
                }
                if engine.stopped() {
                    return Ok(());
                }
                engine.execute_operation(id).await
            }
            .await;
            if let Err(err) = result {
                tracing::warn!(
                    operation_id = id,
                    code = code_text(err.code),
                    "No se pudo guardar el avance de la operación"
                );
            }
        });
    }

    async fn execute_operation(&self, id: OperationId) -> Result<()> {
        let accounts: BTreeSet<_> = self
            .store(move |store| store.pending_items(id))
            .await?
            .into_iter()
            .map(|item| item.account_id)
            .collect();
        let mut workers = tokio::task::JoinSet::new();
        for account in accounts {
            let engine = self.clone();
            workers.spawn(async move { engine.execute_account(id, account).await });
        }
        let mut failure = None;
        let mut storage_error = None;
        while let Some(result) = workers.join_next().await {
            match result {
                Ok(Ok(code)) => failure = failure.or(code),
                Ok(Err(err)) => {
                    storage_error.get_or_insert(err);
                }
                Err(_) => {
                    storage_error
                        .get_or_insert(error(ErrorCode::Internal, "Falló la tarea de papelera"));
                }
            }
        }
        if let Some(err) = storage_error {
            return Err(err);
        }
        if self.stopped() {
            return Ok(());
        }
        let operation = self.operation(id).await?;
        let state = match (operation.moved, operation.failed) {
            (_, 0) => Done,
            (0, _) => Failed,
            _ => Partial,
        };
        let code = if operation.failed == 0 {
            None
        } else {
            operation.error.as_deref().and_then(saved_code).or(failure).or(Some("internal"))
        };
        if self.transition(id, &[Running], state, code).await? {
            self.publish_operations(vec![id]).await?;
        }
        Ok(())
    }

    async fn execute_account(
        &self,
        id: OperationId,
        account: AccountId,
    ) -> Result<Option<&'static str>> {
        let locks = self.locks(account).await;
        let mut backoff = self.inner.config.retry_base.min(Duration::from_secs(300));
        while !self.stopped() {
            let _session = locks.session.lock().await;
            if self.stopped() || self.pending_for(id, account).await?.is_empty() {
                return Ok(None);
            }
            let result = self.move_account(id, account).await;
            self.note_auth(account, result.as_ref().err().map(|err| err.code)).await;
            match result {
                Ok(()) => return Ok(None),
                Err(err) if err.is_retryable() => {
                    drop(_session);
                    if !self.sleep(backoff).await {
                        return Ok(None);
                    }
                    backoff = sync::next_backoff(backoff);
                }
                Err(err) if matches!(err.code, ErrorCode::Storage | ErrorCode::Internal) => {
                    return Err(err);
                }
                Err(err) => {
                    let code = code_text(err.code);
                    let pending = self.pending_for(id, account).await?;
                    let ids: Vec<_> = pending.iter().map(|item| item.message_id).collect();
                    if !ids.is_empty() {
                        self.store(move |store| {
                            store.transition_operation(id, &[Running], Running, Some(code))?;
                            store.finish_items(id, &ids, ItemState::Failed)
                        })
                        .await?;
                        self.publish_operations(vec![id]).await?;
                    }
                    return Ok(Some(code));
                }
            }
        }
        Ok(None)
    }

    async fn pending_for(&self, id: OperationId, account: AccountId) -> Result<Vec<OperationItem>> {
        self.store(move |store| {
            Ok(store
                .pending_items(id)?
                .into_iter()
                .filter(|item| item.account_id == account)
                .collect())
        })
        .await
    }

    async fn move_account(&self, id: OperationId, account: AccountId) -> Result<()> {
        let (mut session, folders, mailbox) = self.connect(account).await?;
        self.check_epoch(account, mailbox.uid_validity).await?;
        let mut pending = self.pending_for(id, account).await?;
        pending.sort_unstable_by_key(|item| item.uid);
        for chunk in pending.chunks(self.inner.config.move_chunk) {
            if self.stopped() {
                break;
            }
            self.move_chunk(id, account, session.as_mut(), &folders, chunk).await?;
        }
        Ok(())
    }

    async fn move_chunk(
        &self,
        id: OperationId,
        account: AccountId,
        session: &mut dyn MailSession,
        folders: &MailFolders,
        chunk: &[OperationItem],
    ) -> Result<()> {
        let first = chunk.iter().map(|item| item.uid).min().unwrap_or(1);
        let last = chunk.iter().map(|item| item.uid).max().unwrap_or(0);
        let present: HashSet<_> = session.list_uids(first, last).await?.into_iter().collect();
        let candidates: Vec<_> =
            chunk.iter().filter(|item| present.contains(&item.uid)).copied().collect();
        let uids: Vec<_> = candidates.iter().map(|item| item.uid).collect();
        let flags = if uids.is_empty() { vec![] } else { session.fetch_flags(&uids).await? };
        let _policy = self.inner.policy.lock().await;
        let mailbox = session.open_all_mail(&folders.all_mail).await?;
        self.check_epoch(account, mailbox.uid_validity).await?;
        let chunk = chunk.to_vec();
        let eligible = self
            .store(move |store| {
                store.update_flags(account, &flags)?;
                let pending: HashSet<_> =
                    store.pending_items(id)?.into_iter().map(|item| item.message_id).collect();
                let missing: Vec<_> = chunk
                    .iter()
                    .filter(|item| {
                        pending.contains(&item.message_id) && !present.contains(&item.uid)
                    })
                    .map(|item| item.message_id)
                    .collect();
                if !missing.is_empty() {
                    store.finish_items(id, &missing, ItemState::Moved)?;
                }
                store.skip_ineligible_items(id)?;
                let pending: HashSet<_> =
                    store.pending_items(id)?.into_iter().map(|item| item.message_id).collect();
                let mut eligible = Vec::new();
                let mut stale = Vec::new();
                for item in candidates.into_iter().filter(|item| pending.contains(&item.message_id))
                {
                    match store.message(item.message_id) {
                        Ok(row) if row.account_id == account && row.uid == item.uid => {
                            eligible.push(item)
                        }
                        Ok(_) => stale.push(item.message_id),
                        Err(err) if err.code == ErrorCode::NotFound => stale.push(item.message_id),
                        Err(err) => return Err(err),
                    }
                }
                if !stale.is_empty() {
                    store.finish_items(id, &stale, ItemState::Skipped)?;
                }
                Ok(eligible)
            })
            .await?;
        if !eligible.is_empty() {
            let uids: Vec<_> = eligible.iter().map(|item| item.uid).collect();
            session.move_to_trash(&uids, &folders.trash).await?;
            let ids: Vec<_> = eligible.iter().map(|item| item.message_id).collect();
            self.store(move |store| store.finish_items(id, &ids, ItemState::Moved)).await?;
        }
        self.publish_operations(vec![id]).await
    }
}

fn invalid_state() -> AltrboxError {
    error(ErrorCode::InvalidState, "La operación ya no permite esta acción")
}

const ERROR_TEXT: &[(ErrorCode, &str)] = &[
    (ErrorCode::AuthFailed, "auth_failed"),
    (ErrorCode::Network, "network"),
    (ErrorCode::RateLimited, "rate_limited"),
    (ErrorCode::AllMailHidden, "all_mail_hidden"),
    (ErrorCode::Unsupported, "unsupported"),
    (ErrorCode::UidValidityChanged, "uid_validity_changed"),
    (ErrorCode::NotFound, "not_found"),
    (ErrorCode::AlreadyExists, "already_exists"),
    (ErrorCode::PreviewExpired, "preview_expired"),
    (ErrorCode::ConfirmationRequired, "confirmation_required"),
    (ErrorCode::InvalidState, "invalid_state"),
    (ErrorCode::BlockedUrl, "blocked_url"),
    (ErrorCode::SecretsUnavailable, "secrets_unavailable"),
    (ErrorCode::InvalidInput, "invalid_input"),
    (ErrorCode::Storage, "storage"),
    (ErrorCode::Internal, "internal"),
];

fn code_text(code: ErrorCode) -> &'static str {
    ERROR_TEXT.iter().find(|(known, _)| *known == code).map_or("internal", |(_, text)| *text)
}

fn saved_code(code: &str) -> Option<&'static str> {
    ERROR_TEXT.iter().map(|(_, text)| *text).find(|text| *text == code)
}
