use super::*;

type Categories = Arc<HashMap<u32, Category>>;

const MAX_BACKOFF: Duration = Duration::from_secs(300);
const LONG_RUN: Duration = Duration::from_secs(60);
/// El estado de los correos viejos se revisa cada hora; el de los recientes, siempre.
/// Antes de mover un correo se vuelve a comprobar el suyo.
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

    /// Con `None` repite el estado actual, para quien se perdió el aviso anterior.
    fn sync_status(
        &self,
        id: AccountId,
        locks: &AccountLocks,
        change: Option<bool>,
        error: Option<ErrorCode>,
    ) {
        // Se avisa con el candado puesto para que los avisos salgan en orden.
        let mut running = locks.running.lock().expect("estado de sincronización");
        *running = change.unwrap_or(*running);
        self.emit(EngineEvent::SyncStatus { account_id: id, running: *running, error });
    }

    /// Si ya hay una en curso no añade otra: solo adelanta su próximo reintento.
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
                // Un buzón que cambió se vuelve a analizar enseguida: no es un fallo.
                let shown = code.filter(|code| *code != ErrorCode::UidValidityChanged);
                engine.sync_status(id, &locks, Some(false), shown);
                match result {
                    Err(err) if err.is_retryable() || err.code == ErrorCode::UidValidityChanged => {
                        // Un corte tras un buen rato de avance no alarga las esperas.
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
                        tracing::warn!(account_id = id, code = ?err.code, "Sincronización detenida");
                        return;
                    }
                    Ok(()) => return,
                }
            }
        });
    }

    /// Cede el turno a quien espera y comprueba que nadie reinició la cuenta entretanto.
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
                "El buzón cambió durante el análisis",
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

    /// `None` si Gmail no las da: es mejor seguir sin categorías que no sincronizar.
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
                tracing::warn!(account_id = id, "Gmail no dio las categorías");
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
        let last_full = *locks.full_check.lock().expect("última revisión");
        let full = last_full.is_none_or(|at| at.elapsed() >= FULL_CHECK);
        // Lo ya guardado se clasifica de una vez; lo nuevo, según se guarda.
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
            // Lo que se descarga ahora ya trae su estado.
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
        // De lo más nuevo a lo más viejo, como el primer análisis.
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
            *locks.full_check.lock().expect("última revisión") = Some(Instant::now());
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
