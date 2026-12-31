use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::*;

#[derive(Default)]
pub(super) struct Changes<'a> {
    pub label: Option<&'a str>,
    pub seen: Option<bool>,
    pub inbox: Option<bool>,
}

impl Engine {
    /// User labels in those accounts. If one account fails, those of the others.
    pub async fn list_labels(&self, account_ids: Option<Vec<AccountId>>) -> Result<Vec<String>> {
        let mut workers = tokio::task::JoinSet::new();
        for account in self.list_accounts().await? {
            if account_ids.as_ref().is_none_or(|ids| ids.contains(&account.id)) {
                let engine = self.clone();
                workers.spawn(async move {
                    let locks = engine.locks(account.id).await;
                    let _session = locks.session.lock().await;
                    engine.connect(account.id).await?.0.labels().await
                });
            }
        }
        // Gmail does not distinguish case between labels.
        let mut names = BTreeMap::new();
        let mut answered = false;
        let mut failure = None;
        while let Some(result) = workers.join_next().await {
            match result {
                Ok(Ok(labels)) => {
                    answered = true;
                    for name in labels {
                        names.entry(name.to_lowercase()).or_insert(name);
                    }
                }
                Ok(Err(err)) => failure = Some(err),
                Err(_) => failure = Some(error(ErrorCode::Internal, "Listing labels failed")),
            }
        }
        match failure {
            Some(err) if !answered => Err(err),
            _ => Ok(names.into_values().collect()),
        }
    }

    /// Adds the label in Gmail, creating it if missing. Repeating it duplicates nothing.
    /// Returns how many messages were labeled.
    pub async fn add_label(&self, selection: MessageSelection, label: &str) -> Result<u32> {
        let name = label::clean_label(label)
            .ok_or_else(|| error(ErrorCode::InvalidInput, "That label name is not valid"))?;
        Ok(
            self.change(selection, Changes { label: Some(&name), ..Changes::default() })
                .await?
                .len() as u32,
        )
    }

    /// Marks as read or unread in Gmail, whatever their previous state.
    /// Returns how many messages were marked.
    pub async fn set_seen(&self, selection: MessageSelection, seen: bool) -> Result<u32> {
        let result =
            self.change(selection, Changes { seen: Some(seen), ..Changes::default() }).await;
        // Also on failure: it may have been left halfway.
        self.emit(EngineEvent::SendersChanged);
        Ok(result?.len() as u32)
    }

    pub async fn set_in_inbox(
        &self,
        selection: MessageSelection,
        in_inbox: bool,
    ) -> Result<Vec<MessageId>> {
        let result =
            self.change(selection, Changes { inbox: Some(in_inbox), ..Changes::default() }).await;
        self.emit(EngineEvent::SendersChanged);
        result
    }

    async fn change(
        &self,
        selection: MessageSelection,
        changes: Changes<'_>,
    ) -> Result<Vec<MessageId>> {
        let rows = self.selected_rows(selection.clone(), None).await?;
        let accounts: BTreeSet<_> = rows.iter().map(|row| row.account_id).collect();
        let mut changed = Vec::new();
        for account in accounts {
            let locks = self.locks(account).await;
            let _session = locks.session.lock().await;
            let result = async {
                let (mut session, _, mailbox) = self.connect(account).await?;
                self.check_epoch(account, mailbox.uid_validity).await?;
                let rows = self.selected_rows(selection.clone(), Some(account)).await?;
                self.change_rows(session.as_mut(), &rows, &changes).await
            }
            .await;
            self.note_auth(account, result.as_ref().err().map(|err| err.code)).await;
            changed.extend(result?);
        }
        Ok(changed)
    }

    pub(super) async fn change_rows(
        &self,
        session: &mut dyn MailSession,
        rows: &[MessageRow],
        changes: &Changes<'_>,
    ) -> Result<Vec<MessageId>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let label = if let Some(name) = changes.label {
            match session
                .labels()
                .await?
                .into_iter()
                .find(|it| it.to_lowercase() == name.to_lowercase())
            {
                Some(existing) => Some(existing),
                None => {
                    session.create_label(name).await?;
                    Some(name.to_owned())
                }
            }
        } else {
            None
        };
        let mut changed = Vec::new();
        for chunk in rows.chunks(self.inner.config.move_chunk) {
            if self.stopped() {
                return Err(error(ErrorCode::Network, "The app is closing"));
            }
            let uids: Vec<_> = chunk.iter().map(|row| row.uid).collect();
            if let Some(name) = &label {
                session.add_label(&uids, name).await?;
            }
            if let Some(inbox) = changes.inbox {
                let (uids, ids): (Vec<_>, Vec<_>) = chunk
                    .iter()
                    .filter(|row| row.in_inbox != inbox)
                    .map(|row| (row.uid, row.id))
                    .unzip();
                if !ids.is_empty() {
                    session.set_in_inbox(&uids, inbox).await?;
                    let saved = ids.clone();
                    self.store(move |store| store.set_in_inbox(&saved, inbox)).await?;
                    changed.extend(ids);
                }
            } else {
                changed.extend(chunk.iter().map(|row| row.id));
            }
            if let Some(seen) = changes.seen {
                session.set_seen(&uids, seen).await?;
                let ids: Vec<_> = chunk.iter().map(|row| row.id).collect();
                self.store(move |store| store.set_seen(&ids, seen)).await?;
            }
        }
        Ok(changed)
    }

    async fn selected_rows(
        &self,
        selection: MessageSelection,
        account: Option<AccountId>,
    ) -> Result<Vec<MessageRow>> {
        self.store(move |store| {
            let page = store.list_messages(&MessageQuery {
                account_ids: account.map(|id| vec![id]).or(selection.account_ids),
                group_by: GroupBy::Address,
                key: None,
                inbox_only: selection.inbox_only,
                category: selection.category,
                since: selection.since,
                search: selection.search,
                offset: 0,
                limit: u32::MAX,
            })?;
            let mut rows = page.messages;
            match selection.target {
                SelectionTarget::Messages { ids } => {
                    let ids: HashSet<_> = ids.into_iter().collect();
                    rows.retain(|row| ids.contains(&row.id));
                }
                SelectionTarget::Senders { group_by, keys, picked } => {
                    let keys: HashSet<_> = keys.into_iter().collect();
                    let picked: HashSet<_> = picked.into_iter().collect();
                    rows.retain(|row| {
                        picked.contains(&row.id)
                            || match group_by {
                                GroupBy::Address => keys.contains(&row.address),
                                GroupBy::Domain => keys.contains(&sender::domain_key(&row.address)),
                            }
                    });
                }
            }
            Ok(rows)
        })
        .await
    }
}
