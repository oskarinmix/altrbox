use super::*;

const MAX_BACKOFF: Duration = Duration::from_secs(300);

impl Engine {
    pub async fn sync_now(&self) -> Result<()> {
        for account in self.list_accounts().await? {
            if account.status == AccountStatus::Ok {
                self.schedule_sync(account.id);
            }
        }
        Ok(())
    }

    pub(super) fn schedule_sync(&self, id: AccountId) {
        self.launch(move |engine| async move {
            let locks = engine.locks(id).await;
            let _sync = locks.sync.lock().await;
            let mut pause = engine.inner.config.retry_base.min(MAX_BACKOFF);
            while !engine.stopped() {
                let result = {
                    let _session = locks.session.lock().await;
                    if engine.stopped() {
                        return;
                    }
                    let result = engine.sync_account(id).await;
                    engine.note_auth(id, result.as_ref().err().map(|err| err.code)).await;
                    result
                };
                match result {
                    Err(err) if err.is_retryable() && engine.sleep(pause).await => {
                        pause = next_backoff(pause);
                    }
                    _ => return,
                }
            }
        });
    }

    pub(super) async fn check_epoch(&self, id: AccountId, uid_validity: u32) -> Result<()> {
        match self.store(move |store| store.sync_state(id)).await?.uid_validity {
            Some(saved) if saved == uid_validity => Ok(()),
            saved => {
                if saved.is_some() {
                    self.reset(id).await?;
                }
                self.schedule_sync(id);
                Err(error(ErrorCode::UidValidityChanged, "Cambió la identidad del buzón"))
            }
        }
    }

    async fn reset(&self, id: AccountId) -> Result<()> {
        let affected = self.store(move |store| store.reset_account(id)).await?;
        self.publish_operations(affected).await?;
        self.emit(EngineEvent::SendersChanged);
        Ok(())
    }

    async fn sync_account(&self, id: AccountId) -> Result<()> {
        let (mut session, _, mailbox) = self.connect(id).await?;
        let mut state = self.store(move |store| store.sync_state(id)).await?;
        if state.uid_validity.is_some_and(|validity| validity != mailbox.uid_validity) {
            self.reset(id).await?;
            state = SyncState::default();
        }
        state.uid_validity = Some(mailbox.uid_validity);
        let last = mailbox.uid_next.saturating_sub(1);
        let present = if last > 0 { session.list_uids(1, last).await? } else { vec![] };
        let batch_size = self.inner.config.batch_size;
        let mut analyzed: u32 = 0;
        let progress = |analyzed| {
            self.emit(EngineEvent::SyncProgress {
                account_id: id,
                analyzed,
                total: mailbox.exists,
                finished: false,
            });
            self.emit(EngineEvent::SendersChanged);
        };
        if !state.backfill_done {
            let stop =
                present.partition_point(|uid| state.lowest_uid.is_none_or(|lowest| *uid < lowest));
            analyzed = present.len().saturating_sub(stop) as u32;
            for uids in present[..stop].rchunks(batch_size) {
                if self.stopped() {
                    return Ok(());
                }
                let batch = session.fetch_headers(uids).await?;
                state.highest_uid = state.highest_uid.max(uids.last().copied());
                state.lowest_uid = uids.first().copied();
                self.store(move |store| store.save_batch(id, &batch, &state)).await?;
                analyzed += uids.len() as u32;
                progress(analyzed);
            }
            state.backfill_done = true;
        }
        let known = state.highest_uid.unwrap_or(0);
        let new = present.partition_point(|uid| *uid <= known);
        for uids in present[new..].chunks(batch_size) {
            if self.stopped() {
                return Ok(());
            }
            let batch = session.fetch_headers(uids).await?;
            state.highest_uid = uids.last().copied();
            state.lowest_uid = state.lowest_uid.or_else(|| uids.first().copied());
            self.store(move |store| store.save_batch(id, &batch, &state)).await?;
            analyzed += uids.len() as u32;
            progress(analyzed);
        }
        for uids in present[..new].chunks(batch_size) {
            if self.stopped() {
                return Ok(());
            }
            let flags = session.fetch_flags(uids).await?;
            self.store(move |store| store.update_flags(id, &flags)).await?;
        }
        let check_through = last.max(state.highest_uid.unwrap_or(0));
        state.last_sync_at = Some(self.inner.deps.clock.now());
        self.store(move |store| {
            store.remove_missing(id, 1, check_through, &present)?;
            store.save_batch(id, &[], &state)
        })
        .await?;
        self.emit(EngineEvent::SendersChanged);
        self.emit(EngineEvent::SyncProgress {
            account_id: id,
            analyzed: mailbox.exists,
            total: mailbox.exists,
            finished: true,
        });
        Ok(())
    }
}

pub(super) fn next_backoff(delay: Duration) -> Duration {
    delay.saturating_mul(2).min(MAX_BACKOFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_caps_at_five_minutes() {
        let mut delay = Duration::from_secs(2);
        let seconds: Vec<_> = (0..11)
            .map(|_| {
                let seconds = delay.as_secs();
                delay = next_backoff(delay);
                seconds
            })
            .collect();
        assert_eq!(seconds, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300, 300]);
    }
}
