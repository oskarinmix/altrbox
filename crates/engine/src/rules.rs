use std::collections::{BTreeSet, HashSet};

use super::{changes::Changes, *};
use altrbox_core::rules::{clean_rule, rule_filter};

fn validated(draft: &RuleDraft) -> Result<RuleDraft> {
    clean_rule(draft).ok_or_else(|| error(ErrorCode::InvalidInput, "La regla no es válida"))
}

fn matching(
    store: &dyn Store,
    draft: &RuleDraft,
    account: Option<AccountId>,
) -> Result<Vec<MessageRow>> {
    let mut page = store.list_messages(&MessageQuery {
        account_ids: account.map(|id| vec![id]),
        group_by: GroupBy::Address,
        key: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        offset: 0,
        limit: u32::MAX,
    })?;
    page.messages.retain(rule_filter(draft));
    Ok(page.messages)
}

fn eligible(
    store: &dyn Store,
    rows: impl IntoIterator<Item = MessageRow>,
    keep_transactional: bool,
) -> Result<Vec<MessageId>> {
    let ids: Vec<_> = rows
        .into_iter()
        .filter(|row| !row.flagged && !(keep_transactional && row.transactional))
        .map(|row| row.id)
        .collect();
    if ids.is_empty() {
        return Ok(ids);
    }
    let targets = store.select_trash_targets(&TrashSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: TrashTarget::Messages { ids },
    })?;
    Ok(targets
        .messages
        .into_iter()
        .filter(|row| !row.flagged && !(keep_transactional && row.transactional))
        .map(|row| row.id)
        .collect())
}

impl Engine {
    pub async fn count_messages(&self, scopes: Vec<MailScope>) -> Result<Vec<u32>> {
        self.store(move |store| store.count_messages(&scopes)).await
    }

    pub async fn list_rules(&self) -> Result<Vec<Rule>> {
        self.store(|store| store.list_rules()).await
    }

    pub async fn save_rule(&self, id: Option<RuleId>, draft: RuleDraft) -> Result<Rule> {
        let draft = validated(&draft)?;
        self.store(move |store| store.save_rule(id, &draft)).await
    }

    pub async fn delete_rule(&self, id: RuleId) -> Result<()> {
        self.store(move |store| store.delete_rule(id)).await
    }

    pub async fn preview_rule(&self, draft: RuleDraft) -> Result<RulePreview> {
        let draft = validated(&draft)?;
        self.store(move |store| {
            let mut rows = matching(store, &draft, None)?;
            let found = rows.len();
            if let RuleAction::Trash { keep_transactional } = draft.action {
                let ids = eligible(store, rows.iter().cloned(), keep_transactional)?;
                let ids: HashSet<_> = ids.into_iter().collect();
                rows.retain(|row| ids.contains(&row.id));
            }
            let total = rows.len() as u32;
            let kept = (found - rows.len()) as u32;
            rows.truncate(5);
            Ok(RulePreview { total, kept, samples: rows })
        })
        .await
    }

    pub async fn apply_rule(&self, id: RuleId) -> Result<u32> {
        let rule = self
            .list_rules()
            .await?
            .into_iter()
            .find(|rule| rule.id == id)
            .ok_or_else(|| error(ErrorCode::NotFound, "No existe la regla"))?;
        let draft = validated(&rule.draft)?;
        if let RuleAction::Trash { keep_transactional } = draft.action {
            return self
                .queue_rule_trash(move |store| {
                    let rows = matching(store, &draft, None)?;
                    Ok((eligible(store, rows, keep_transactional)?, Vec::new(), Vec::new()))
                })
                .await;
        }
        let result = self.organize_existing(&draft).await;
        self.emit(EngineEvent::SendersChanged);
        result
    }

    async fn organize_existing(&self, draft: &RuleDraft) -> Result<u32> {
        let mut count = 0;
        for account in self.list_accounts().await? {
            let locks = self.locks(account.id).await;
            let _session = locks.session.lock().await;
            let id = account.id;
            let query = draft.clone();
            let rows = self.store(move |store| matching(store, &query, Some(id))).await?;
            if rows.is_empty() {
                continue;
            }
            let (mut session, _, mailbox) = self.connect(id).await?;
            self.check_epoch(id, mailbox.uid_validity).await?;
            let result = self.organize(session.as_mut(), draft, &rows).await;
            self.note_auth(id, result.as_ref().err().map(|err| err.code)).await;
            count += result?;
        }
        Ok(count)
    }

    async fn organize(
        &self,
        session: &mut dyn MailSession,
        draft: &RuleDraft,
        rows: &[MessageRow],
    ) -> Result<u32> {
        let RuleAction::Organize { label, archive, mark_seen } = &draft.action else {
            return Ok(0);
        };
        self.change_rows(
            session,
            rows,
            &Changes {
                label: label.as_deref(),
                inbox: archive.then_some(false),
                seen: mark_seen.then_some(true),
            },
        )
        .await?;
        Ok(rows.len() as u32)
    }

    pub(super) async fn apply_incoming_rules(
        &self,
        id: AccountId,
        session: &mut dyn MailSession,
    ) -> Result<()> {
        let rows = self.store(move |store| store.rule_queue(id)).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let rules: Vec<_> =
            self.list_rules().await?.into_iter().filter(|rule| rule.draft.enabled).collect();
        let mut applied = Vec::new();
        for rule in &rules {
            if matches!(rule.draft.action, RuleAction::Organize { .. }) {
                let filter = rule_filter(&rule.draft);
                let matching: Vec<_> = rows.iter().filter(|row| filter(row)).cloned().collect();
                let result = self.organize(session, &rule.draft, &matching).await;
                if !matching.is_empty() {
                    self.emit(EngineEvent::SendersChanged);
                }
                match result {
                    Ok(count) if count > 0 => applied.push((rule.id, count)),
                    Ok(_) => {}
                    Err(err)
                        if matches!(err.code, ErrorCode::InvalidInput | ErrorCode::Unsupported) =>
                    {
                        tracing::warn!(code = ?err.code, "Gmail rechazó una acción de organización");
                    }
                    Err(err) => return Err(err),
                }
            }
        }
        self.queue_rule_trash(move |store| {
            let mut trash = BTreeSet::new();
            // Se vuelven a leer: el usuario pudo quitar una mientras se organizaba.
            for rule in store.list_rules()?.into_iter().filter(|rule| rule.draft.enabled) {
                if let RuleAction::Trash { keep_transactional } = rule.draft.action {
                    let filter = rule_filter(&rule.draft);
                    let ids = eligible(
                        store,
                        rows.iter().filter(|row| filter(row)).cloned(),
                        keep_transactional,
                    )?;
                    if !ids.is_empty() {
                        applied.push((rule.id, ids.len() as u32));
                        trash.extend(ids);
                    }
                }
            }
            Ok((trash.into_iter().collect(), rows.into_iter().map(|row| row.id).collect(), applied))
        })
        .await?;
        Ok(())
    }

    async fn queue_rule_trash(
        &self,
        select: impl FnOnce(&dyn Store) -> Result<RuleBatch> + Send + 'static,
    ) -> Result<u32> {
        let mut queue = self.inner.queue.lock().await;
        let _policy = self.inner.policy.lock().await;
        let created_at = self.inner.deps.clock.now();
        let delay = self.inner.config.undo;
        let operation = self
            .store(move |store| {
                let (message_ids, examined, applied) = select(store)?;
                let operation =
                    if message_ids.is_empty() {
                        None
                    } else {
                        Some(store.create_operation(&NewOperation {
                            message_ids,
                            include_flagged: false,
                            created_at,
                            execute_after:
                                created_at.saturating_add(
                                    i64::try_from(delay.as_secs()).unwrap_or(i64::MAX),
                                ),
                        })?)
                    };
                if !examined.is_empty()
                    && let Err(err) = store.finish_rules(&examined, &applied)
                {
                    // El contrato del almacén ofrece dos escrituras separadas.
                    if let Some(operation) = operation {
                        store.transition_operation(
                            operation.id,
                            &[OperationState::Waiting],
                            OperationState::Cancelled,
                            None,
                        )?;
                    }
                    return Err(err);
                }
                Ok(operation)
            })
            .await?;
        let Some(operation) = operation else { return Ok(0) };
        let deadline = Instant::now() + delay;
        queue.insert(operation.id, deadline);
        let total = operation.total;
        self.schedule_operation(operation.id, Some(deadline));
        self.publish_operation(operation);
        Ok(total)
    }
}

type RuleBatch = (Vec<MessageId>, Vec<MessageId>, Vec<(RuleId, u32)>);
