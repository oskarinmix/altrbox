use super::*;

type Categories = Arc<HashMap<u32, Category>>;

const MAX_BACKOFF: Duration = Duration::from_secs(300);
const LONG_RUN: Duration = Duration::from_secs(60);
/// The state of old messages is checked hourly; that of recent ones, always.
/// Before moving a message its state is checked again.
const FULL_CHECK: Duration = Duration::from_secs(3600);
const RECENT: usize = 2000;

impl Engine {
    pub async fn sync_now(&self) -> Result<()> {
        for account in self.list_accounts().await? {
            if account.status == AccountStatus::Ok {
                self.schedule_sync(account.id);
            }
        }
        Ok(())
    }

    /// With `None` repeats the current state, for whoever missed the previous notice.
    fn sync_status(
        &self,
        id: AccountId,
        locks: &AccountLocks,
        change: Option<bool>,
        error: Option<ErrorCode>,
    ) {
        // Notify while holding the lock so notices go out in order.
        let mut running = locks.running.lock().expect("sync state");
        *running = change.unwrap_or(*running);
        self.emit(EngineEvent::SyncStatus { account_id: id, running: *running, error });
    }

    /// If one is already running no other is added: it only brings its next retry forward.
    pub(super) fn schedule_sync(&self, id: AccountId) {
        self.launch(move |engine| async move {
            let locks = engine.locks(id).await;
            let Ok(_sync) = locks.sync.try_lock() else {
                locks.wake.notify_one();
                engine.sync_status(id, &locks, None, None);
                return;
            };
            let base = engine.inner.config.retry_base.min(MAX_BACKOFF);
            let mut pause = base;
            while !engine.stopped() {
                let started = Instant::now();
                engine.sync_status(id, &locks, Some(true), None);
                let result = engine.sync_account(id, &locks).await;
                let code = result.as_ref().err().map(|err| err.code);
                engine.note_auth(id, code).await;
                // A mailbox that changed is scanned again right away: it is not a failure.
                let shown = code.filter(|code| *code != ErrorCode::UidValidityChanged);
                engine.sync_status(id, &locks, Some(false), shown);
                match result {
                    Err(err) if err.is_retryable() || err.code == ErrorCode::UidValidityChanged => {
                        // A drop after a good stretch of progress does not lengthen the waits.
                        if started.elapsed() > LONG_RUN {
                            pause = base;
                        }
                        tokio::select! {
                            awake = engine.sleep(pause) => if !awake { return },
                            _ = locks.wake.notified() => {}
                        }
                        pause = next_backoff(pause);
                    }
                    Err(err) => {
                        tracing::warn!(account_id = id, code = ?err.code, "Sync stopped");
                        return;
                    }
                    Ok(()) => return,
                }
            }
        });
    }

    /// Yields the turn to whoever is waiting and checks nobody reset the account meanwhile.
    async fn next_turn<'a>(
        &self,
        id: AccountId,
        locks: &'a AccountLocks,
        turn: MutexGuard<'a, ()>,
        saved: &SyncState,
    ) -> Result<MutexGuard<'a, ()>> {
        drop(turn);
        let turn = locks.session.lock().await;
        if self.store(move |store| store.sync_state(id)).await? != *saved {
            return Err(error(
                ErrorCode::UidValidityChanged,
                "The mailbox changed during the scan",
            ));
        }
        Ok(turn)
    }

    pub(super) async fn check_epoch(&self, id: AccountId, uid_validity: u32) -> Result<()> {
        match self.store(move |store| store.sync_state(id)).await?.uid_validity {
            Some(saved) if saved == uid_validity => Ok(()),
            saved => {
                if saved.is_some() {
                    self.reset(id).await?;
                }
                self.schedule_sync(id);
                Err(error(ErrorCode::UidValidityChanged, "The mailbox identity changed"))
            }
        }
    }

    async fn reset(&self, id: AccountId) -> Result<()> {
        let affected = self.store(move |store| store.reset_account(id)).await?;
        self.publish_operations(affected).await?;
        self.emit(EngineEvent::SendersChanged);
        Ok(())
    }

    /// `None` if Gmail does not give them: better to go on without categories than not sync.
    async fn read_categories(
        &self,
        id: AccountId,
        session: &mut dyn MailSession,
        first: u32,
        last: u32,
    ) -> Result<Option<Categories>> {
        match session.categories(first, last).await {
            Ok(found) => Ok(Some(Arc::new(found))),
            Err(err) if err.code == ErrorCode::Unsupported => {
                tracing::warn!(account_id = id, "Gmail did not return the categories");
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }

    async fn sort_saved(
        &self,
        id: AccountId,
        first: u32,
        last: u32,
        categories: &Option<Categories>,
    ) -> Result<u32> {
        let Some(categories) = categories.clone() else { return Ok(0) };
        self.store(move |store| store.set_categories(id, first, last, &categories)).await
    }

    async fn sync_account(&self, id: AccountId, locks: &AccountLocks) -> Result<()> {
        let mut turn = locks.session.lock().await;
        if self.stopped() {
            return Ok(());
        }
        let (mut session, _, mailbox) = self.connect(id).await?;
        let mut state = self.store(move |store| store.sync_state(id)).await?;
        if state.uid_validity.is_some_and(|validity| validity != mailbox.uid_validity) {
            self.reset(id).await?;
            state = SyncState::default();
        }
        let mut saved = state;
        state.uid_validity = Some(mailbox.uid_validity);
        let last = mailbox.uid_next.saturating_sub(1);
        let present = if last > 0 { session.list_uids(1, last).await? } else { vec![] };
        let last_full = *locks.full_check.lock().expect("last full check");
        let full = last_full.is_none_or(|at| at.elapsed() >= FULL_CHECK);
        // What is already stored gets classified in one go; new mail, as it is saved.
        let oldest = if full || !state.backfill_done {
            1
        } else {
            let known = present.partition_point(|uid| Some(*uid) <= state.highest_uid);
            present.get(known.saturating_sub(RECENT)).copied().unwrap_or(1)
        };
        let categories = if present.is_empty() {
            None
        } else {
            self.read_categories(id, session.as_mut(), oldest, last).await?
        };
        if self.sort_saved(id, oldest, last, &categories).await? > 0 {
            self.emit(EngineEvent::SendersChanged);
        }
        let batch_size = self.inner.config.batch_size;
        let mut analyzed: u32 = 0;
        let mut checked = 0;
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
            // What is downloaded now already carries its state.
            checked = stop;
            for uids in present[..stop].rchunks(batch_size) {
                if self.stopped() {
                    return Ok(());
                }
                turn = self.next_turn(id, locks, turn, &saved).await?;
                let batch = session.fetch_headers(uids).await?;
                state.highest_uid = state.highest_uid.max(uids.last().copied());
                state.lowest_uid = uids.first().copied();
                self.store(move |store| store.save_batch(id, &batch, &state)).await?;
                saved = state;
                self.sort_saved(id, uids[0], uids[uids.len() - 1], &categories).await?;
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
            turn = self.next_turn(id, locks, turn, &saved).await?;
            let batch = session.fetch_headers(uids).await?;
            state.highest_uid = uids.last().copied();
            state.lowest_uid = state.lowest_uid.or_else(|| uids.first().copied());
            self.store(move |store| store.save_batch(id, &batch, &state)).await?;
            saved = state;
            self.sort_saved(id, uids[0], uids[uids.len() - 1], &categories).await?;
            analyzed += uids.len() as u32;
            progress(analyzed);
        }
        let first = if full { checked } else { checked.max(new.saturating_sub(RECENT)) };
        // Newest to oldest, like the first scan.
        for uids in present[first.min(new)..new].rchunks(batch_size) {
            if self.stopped() {
                return Ok(());
            }
            turn = self.next_turn(id, locks, turn, &saved).await?;
            let flags = session.fetch_flags(uids).await?;
            if self.store(move |store| store.update_flags(id, &flags)).await? > 0 {
                self.emit(EngineEvent::SendersChanged);
            }
        }
        if full {
            *locks.full_check.lock().expect("last full check") = Some(Instant::now());
        }
        let _turn = self.next_turn(id, locks, turn, &saved).await?;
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
        self.apply_incoming_rules(id, session.as_mut()).await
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
