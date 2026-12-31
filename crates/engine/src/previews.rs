use std::collections::{BTreeMap, HashSet};

use super::*;

#[derive(Default)]
pub(super) struct Previews {
    trash: HashMap<String, Expiring<FrozenTrash>>,
    unsubscribe: HashMap<String, Expiring<Vec<UnsubscribeItem>>>,
}

struct Expiring<T> {
    deadline: Instant,
    payload: T,
}

pub(super) struct FrozenTrash {
    ids: Vec<MessageId>,
    include_flagged: bool,
    /// These go even if starred.
    picked: HashSet<MessageId>,
    transactional: HashSet<MessageId>,
}

fn expired() -> AltrboxError {
    error(ErrorCode::PreviewExpired, "The preview expired or was already used")
}

impl Engine {
    pub async fn preview_trash(&self, selection: TrashSelection) -> Result<TrashPreview> {
        let include_flagged = selection.includes_flagged();
        let picked = selection.target.picked().iter().copied().collect();
        let targets = self.store(move |store| store.select_trash_targets(&selection)).await?;
        let mut senders = BTreeMap::new();
        let mut ids = Vec::new();
        let mut transactional = HashSet::new();
        let mut transactional_size_bytes = 0;
        let mut size_bytes = 0;
        for row in targets.messages {
            ids.push(row.id);
            if row.transactional {
                transactional.insert(row.id);
                transactional_size_bytes += u64::from(row.size);
            }
            size_bytes += u64::from(row.size);
            let sender = senders.entry((row.account_id, row.address.clone())).or_insert(
                TrashPreviewSender {
                    account_id: row.account_id,
                    address: row.address,
                    name: row.name,
                    count: 0,
                    transactional: 0,
                },
            );
            sender.count += 1;
            sender.transactional += u32::from(row.transactional);
        }
        let preview_id = uuid::Uuid::new_v4().to_string();
        let mut previews = self.inner.previews.lock().await;
        let now = Instant::now();
        previews.trash.retain(|_, entry| entry.deadline > now);
        let total = ids.len() as u32;
        let transactional_count = transactional.len() as u32;
        previews.trash.insert(
            preview_id.clone(),
            Expiring {
                deadline: now + self.inner.config.preview_ttl,
                payload: FrozenTrash { ids, transactional, include_flagged, picked },
            },
        );
        Ok(TrashPreview {
            preview_id,
            total,
            size_bytes,
            senders: senders.into_values().collect(),
            skipped_flagged: targets.skipped_flagged,
            skipped_protected: targets.skipped_protected,
            transactional: transactional_count,
            transactional_size_bytes,
        })
    }

    pub async fn confirm_trash(
        &self,
        preview_id: &str,
        accept_transactional: bool,
    ) -> Result<Operation> {
        let mut queue = self.inner.queue.lock().await;
        let _policy = self.inner.policy.lock().await;
        let mut previews = self.inner.previews.lock().await;
        let now = Instant::now();
        let entry = previews
            .trash
            .get(preview_id)
            .filter(|entry| entry.deadline > now)
            .ok_or_else(expired)?;
        // Unless accepted they are kept; if there are no others, nothing is left to send.
        let excluded = if accept_transactional { 0 } else { entry.payload.transactional.len() };
        if excluded > 0 && excluded == entry.payload.ids.len() {
            return Err(error(
                ErrorCode::ConfirmationRequired,
                "All messages look like receipts, orders or codes",
            ));
        }
        let mut frozen = previews.trash.remove(preview_id).ok_or_else(expired)?.payload;
        if excluded > 0 {
            frozen.ids.retain(|id| !frozen.transactional.contains(id));
        }
        if frozen.ids.is_empty() {
            return Err(error(ErrorCode::InvalidInput, "The selection is empty"));
        }
        let created_at = self.inner.deps.clock.now();
        let delay = self.inner.config.undo;
        let operation = self
            .store(move |store| {
                let visible = store.select_trash_targets(&TrashSelection {
                    account_ids: None,
                    inbox_only: false,
                    category: None,
                    since: None,
                    search: None,
                    target: TrashTarget::Messages { ids: frozen.ids.clone() },
                })?;
                if visible.messages.len() != frozen.ids.len()
                    || visible.messages.iter().any(|row| {
                        row.flagged && !frozen.include_flagged && !frozen.picked.contains(&row.id)
                    })
                {
                    return Err(expired());
                }
                // The operation has a single flag: with starred emails picked one by one, an
                // email of the groups starred from here on is no longer skipped.
                let include_flagged =
                    frozen.include_flagged || visible.messages.iter().any(|row| row.flagged);
                store.create_operation(&NewOperation {
                    message_ids: frozen.ids,
                    include_flagged,
                    created_at,
                    execute_after: created_at
                        .saturating_add(i64::try_from(delay.as_secs()).unwrap_or(i64::MAX)),
                })
            })
            .await?;
        let deadline = Instant::now() + delay;
        queue.insert(operation.id, deadline);
        self.publish_operation(operation.clone());
        self.schedule_operation(operation.id, Some(deadline));
        Ok(operation)
    }

    pub async fn preview_unsubscribe(
        &self,
        account_ids: Option<Vec<AccountId>>,
        group_by: GroupBy,
        keys: Vec<String>,
    ) -> Result<UnsubscribePreview> {
        let sources = self
            .store(move |store| {
                let sources = store.unsubscribe_sources(account_ids.as_deref(), group_by, &keys)?;
                if sources.is_empty() {
                    return Ok(sources);
                }
                let protected = protected_addresses(store)?;
                Ok(sources.into_iter().filter(|s| !protected.contains(&s.address)).collect())
            })
            .await?;
        let items: Vec<_> = sources
            .into_iter()
            .filter_map(|source| {
                let method = self.inner.deps.web.unsubscribe_method(&source.headers);
                (method != UnsubscribeMethod::None).then_some(UnsubscribeItem {
                    account_id: source.account_id,
                    address: source.address,
                    name: source.name,
                    method,
                })
            })
            .collect();
        let preview_id = uuid::Uuid::new_v4().to_string();
        let mut previews = self.inner.previews.lock().await;
        let now = Instant::now();
        previews.unsubscribe.retain(|_, entry| entry.deadline > now);
        previews.unsubscribe.insert(
            preview_id.clone(),
            Expiring { deadline: now + self.inner.config.preview_ttl, payload: items.clone() },
        );
        Ok(UnsubscribePreview { preview_id, items })
    }

    pub async fn confirm_unsubscribe(&self, preview_id: &str) -> Result<Vec<UnsubscribeResult>> {
        let entry = self
            .inner
            .previews
            .lock()
            .await
            .unsubscribe
            .remove(preview_id)
            .filter(|entry| entry.deadline > Instant::now())
            .ok_or_else(expired)?;
        let mut results = Vec::new();
        let mut storage_error = None;
        for item in entry.payload {
            let locks = self.locks(item.account_id).await;
            let _account = locks.session.lock().await;
            let _policy = self.inner.policy.lock().await;
            let account_id = item.account_id;
            let address = item.address.clone();
            let eligible = self
                .store(move |store| {
                    store.account(account_id)?;
                    sender_allows_unsubscribe(store, account_id, &address)
                })
                .await;
            let outcome = match eligible {
                Err(err) => UnsubscribeOutcome::Failed { code: err.code },
                Ok(false) => UnsubscribeOutcome::Failed { code: ErrorCode::InvalidState },
                Ok(true) => match item.method {
                    UnsubscribeMethod::OneClick { url, .. } => {
                        match self.inner.deps.web.one_click_unsubscribe(&url).await {
                            Ok(()) => UnsubscribeOutcome::Requested,
                            Err(err) => UnsubscribeOutcome::Failed { code: err.code },
                        }
                    }
                    UnsubscribeMethod::Browser { url, domain } => {
                        UnsubscribeOutcome::OpenBrowser { url, domain }
                    }
                    UnsubscribeMethod::Mail { address } => {
                        UnsubscribeOutcome::NeedsMail { address }
                    }
                    UnsubscribeMethod::None => continue,
                },
            };
            let result =
                UnsubscribeResult { account_id: item.account_id, address: item.address, outcome };
            let saved = result.clone();
            let now = self.inner.deps.clock.now();
            if let Err(err) = self.store(move |store| store.record_unsubscribe(&saved, now)).await {
                storage_error.get_or_insert(err);
            }
            results.push(result);
        }
        self.emit(EngineEvent::SendersChanged);
        storage_error.map_or(Ok(results), Err)
    }
}

fn sender_allows_unsubscribe(store: &dyn Store, account: AccountId, address: &str) -> Result<bool> {
    let senders = store.list_senders(&SenderQuery {
        account_ids: Some(vec![account]),
        group_by: GroupBy::Address,
        inbox_only: false,
        category: None,
        since: None,
        search: Some(address.to_owned()),
        suggested: false,
        sort: SenderSort::Name,
        descending: false,
        offset: 0,
        limit: u32::MAX,
    })?;
    Ok(senders.groups.iter().any(|group| group.key == address && !group.protected))
}

fn protected_addresses(store: &dyn Store) -> Result<HashSet<String>> {
    let senders = store.list_senders(&SenderQuery {
        account_ids: None,
        group_by: GroupBy::Address,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        suggested: false,
        sort: SenderSort::Name,
        descending: false,
        offset: 0,
        limit: u32::MAX,
    })?;
    Ok(senders.groups.into_iter().filter(|g| g.protected).map(|g| g.key).collect())
}
