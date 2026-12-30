//! Coordinación de cuentas, sincronización y acciones de Altrbox.

mod changes;
mod operations;
mod previews;
mod rules;
mod sync;

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};

use altrbox_core::*;
use tokio::{
    sync::{Mutex, MutexGuard, Notify, broadcast, watch},
    task::JoinHandle,
    time::Instant,
};

pub struct Deps {
    pub store: Arc<dyn Store>,
    pub mail: Arc<dyn MailConnector>,
    pub secrets: Arc<dyn SecretStore>,
    pub renderer: Arc<dyn ContentRenderer>,
    pub web: Arc<dyn WebActions>,
    pub clock: Arc<dyn Clock>,
}

pub struct EngineConfig {
    pub undo: Duration,
    pub sync_interval: Duration,
    pub batch_size: usize,
    pub move_chunk: usize,
    pub preview_ttl: Duration,
    pub retry_base: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            undo: Duration::from_secs(10),
            sync_interval: Duration::from_secs(300),
            batch_size: 500,
            move_chunk: 200,
            preview_ttl: Duration::from_secs(600),
            retry_base: Duration::from_secs(2),
        }
    }
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct AccountLocks {
    /// Turno sobre los datos de la cuenta. La sincronización lo cede entre lotes.
    session: Mutex<()>,
    /// Una sola sincronización a la vez.
    sync: Mutex<()>,
    /// Si se está sincronizando ahora mismo, para avisar a la interfaz.
    running: StdMutex<bool>,
    /// Adelanta el reintento de una sincronización en espera.
    wake: Notify,
    /// Última revisión del estado de todos los correos.
    full_check: StdMutex<Option<Instant>>,
}

struct Inner {
    deps: Deps,
    config: EngineConfig,
    events: broadcast::Sender<EngineEvent>,
    stop: watch::Sender<bool>,
    tasks: StdMutex<Vec<JoinHandle<()>>>,
    shutdown: Mutex<()>,
    accounts: Mutex<()>,
    locks: Mutex<HashMap<AccountId, Arc<AccountLocks>>>,
    policy: Mutex<()>,
    queue: Mutex<HashMap<OperationId, Instant>>,
    previews: Mutex<previews::Previews>,
}

fn error(code: ErrorCode, message: &str) -> AltrboxError {
    AltrboxError::new(code, message)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| error(ErrorCode::Internal, "Falló una tarea local"))?
}

fn clean_password(password: Secret) -> Secret {
    Secret::new(password.expose().chars().filter(|c| !c.is_whitespace()).collect::<String>())
}

impl Engine {
    pub async fn start(deps: Deps, config: EngineConfig) -> Result<Engine> {
        if config.batch_size == 0
            || config.move_chunk == 0
            || config.sync_interval.is_zero()
            || config.retry_base.is_zero()
        {
            return Err(error(ErrorCode::InvalidInput, "La configuración contiene un límite nulo"));
        }
        let (events, _) = broadcast::channel(256);
        let (stop, _) = watch::channel(false);
        let engine = Self {
            inner: Arc::new(Inner {
                deps,
                config,
                events,
                stop,
                tasks: StdMutex::default(),
                shutdown: Mutex::default(),
                accounts: Mutex::default(),
                locks: Mutex::default(),
                policy: Mutex::default(),
                queue: Mutex::default(),
                previews: Mutex::default(),
            }),
        };
        engine.recover_operations().await?;
        engine.sync_now().await?;
        engine.launch(|engine| async move {
            while engine.sleep(engine.inner.config.sync_interval).await {
                let _ = engine.sync_now().await;
            }
        });
        Ok(engine)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    pub async fn shutdown(&self) {
        let _shutdown = self.inner.shutdown.lock().await;
        let tasks = {
            let mut tasks = self.inner.tasks.lock().expect("registro de tareas");
            self.inner.stop.send_replace(true);
            std::mem::take(&mut *tasks)
        };
        for task in tasks {
            let _ = task.await;
        }
    }

    fn launch<F>(&self, work: impl FnOnce(Self) -> F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut tasks = self.inner.tasks.lock().expect("registro de tareas");
        if !self.stopped() {
            tasks.retain(|task| !task.is_finished());
            tasks.push(tokio::spawn(work(self.clone())));
        }
    }

    fn stopped(&self) -> bool {
        *self.inner.stop.borrow()
    }

    async fn sleep(&self, duration: Duration) -> bool {
        self.sleep_until(Instant::now() + duration).await
    }

    async fn sleep_until(&self, deadline: Instant) -> bool {
        let mut stop = self.inner.stop.subscribe();
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => false,
            _ = tokio::time::sleep_until(deadline) => true,
        }
    }

    fn emit(&self, event: EngineEvent) {
        let _ = self.inner.events.send(event);
    }

    async fn store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn Store) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.inner.deps.store.clone();
        blocking(move || work(store.as_ref())).await
    }

    async fn locks(&self, id: AccountId) -> Arc<AccountLocks> {
        self.inner.locks.lock().await.entry(id).or_default().clone()
    }

    async fn account(&self, id: AccountId) -> Result<Account> {
        self.store(move |store| store.account(id)).await
    }

    async fn status(&self, id: AccountId, status: AccountStatus) -> Result<()> {
        self.store(move |store| store.set_account_status(id, status)).await?;
        self.emit(EngineEvent::AccountStatusChanged { account_id: id, status });
        Ok(())
    }

    async fn connect(
        &self,
        id: AccountId,
    ) -> Result<(Box<dyn MailSession>, MailFolders, MailboxStatus)> {
        let account = self.account(id).await?;
        if account.status == AccountStatus::NeedsReconnect {
            return Err(error(ErrorCode::AuthFailed, "Hay que reconectar la cuenta"));
        }
        let secrets = self.inner.deps.secrets.clone();
        let email = account.email.clone();
        let password = blocking(move || secrets.get(&email)).await;
        let credentials = match password {
            Ok(password) => Credentials {
                email: account.email,
                host: account.host,
                port: account.port,
                password,
            },
            Err(err) if err.code == ErrorCode::NotFound => {
                self.status(id, AccountStatus::NeedsReconnect).await?;
                return Err(error(ErrorCode::AuthFailed, "Falta la contraseña de la cuenta"));
            }
            Err(err) => return Err(err),
        };
        let result: Result<_> = async {
            let mut session = self.inner.deps.mail.connect(&credentials).await?;
            let folders = match account.folders {
                Some(folders) => folders,
                None => session.folders().await?,
            };
            let status = session.open_all_mail(&folders.all_mail).await?;
            Ok((session, folders, status))
        }
        .await;
        self.note_auth(id, result.as_ref().err().map(|err| err.code)).await;
        result
    }

    async fn note_auth(&self, id: AccountId, code: Option<ErrorCode>) {
        if code == Some(ErrorCode::AuthFailed)
            && self
                .account(id)
                .await
                .is_ok_and(|account| account.status != AccountStatus::NeedsReconnect)
        {
            let _ = self.status(id, AccountStatus::NeedsReconnect).await;
        }
    }

    pub async fn add_account(&self, email: &str, password: Secret) -> Result<Account> {
        let email = sender::normalize_address(email);
        if email.is_empty() || email.matches('@').count() != 1 {
            return Err(error(ErrorCode::InvalidInput, "La dirección de correo no es válida"));
        }
        let _accounts = self.inner.accounts.lock().await;
        if self.list_accounts().await?.iter().any(|account| account.email == email) {
            return Err(error(ErrorCode::AlreadyExists, "La cuenta ya existe"));
        }
        let credentials = Credentials {
            email,
            password: clean_password(password),
            host: "imap.gmail.com".into(),
            port: 993,
        };
        let folders = self.inner.deps.mail.connect(&credentials).await?.folders().await?;
        let new = NewAccount {
            email: credentials.email,
            host: credentials.host,
            port: credentials.port,
            folders,
        };
        let store = self.inner.deps.store.clone();
        let secrets = self.inner.deps.secrets.clone();
        let account = blocking(move || {
            secrets.set(&new.email, &credentials.password)?;
            match store.add_account(&new) {
                Ok(account) => Ok(account),
                Err(err) => {
                    secrets.delete(&new.email)?;
                    Err(err)
                }
            }
        })
        .await?;
        self.schedule_sync(account.id);
        Ok(account)
    }

    pub async fn reconnect_account(&self, id: AccountId, password: Secret) -> Result<()> {
        let locks = self.locks(id).await;
        let _session = locks.session.lock().await;
        let account = self.account(id).await?;
        let credentials = Credentials {
            email: account.email,
            host: account.host,
            port: account.port,
            password: clean_password(password),
        };
        let folders = self.inner.deps.mail.connect(&credentials).await?.folders().await?;
        let secrets = self.inner.deps.secrets.clone();
        blocking(move || secrets.set(&credentials.email, &credentials.password)).await?;
        self.store(move |store| store.set_account_folders(id, &folders)).await?;
        self.status(id, AccountStatus::Ok).await?;
        self.schedule_sync(id);
        Ok(())
    }

    pub async fn list_accounts(&self) -> Result<Vec<Account>> {
        self.store(|store| store.list_accounts()).await
    }

    pub async fn remove_account(&self, id: AccountId) -> Result<()> {
        let _accounts = self.inner.accounts.lock().await;
        let locks = self.locks(id).await;
        let _session = locks.session.lock().await;
        let account = self.account(id).await?;
        let secrets = self.inner.deps.secrets.clone();
        let affected = self
            .store(move |store| {
                let password = match secrets.get(&account.email) {
                    Ok(password) => Some(password),
                    Err(err) if err.code == ErrorCode::NotFound => None,
                    Err(err) => return Err(err),
                };
                secrets.delete(&account.email)?;
                match store.remove_account(id) {
                    Ok(affected) => Ok(affected),
                    Err(err) => {
                        if let Some(password) = password {
                            secrets.set(&account.email, &password)?;
                        }
                        Err(err)
                    }
                }
            })
            .await?;
        self.publish_operations(affected).await?;
        self.emit(EngineEvent::SendersChanged);
        Ok(())
    }

    pub async fn list_senders(&self, query: SenderQuery) -> Result<SenderPage> {
        self.store(move |store| store.list_senders(&query)).await
    }

    pub async fn list_messages(&self, query: MessageQuery) -> Result<MessagePage> {
        self.store(move |store| store.list_messages(&query)).await
    }

    pub async fn set_sender_protected(
        &self,
        addresses: Vec<String>,
        protected: bool,
    ) -> Result<()> {
        let _policy = self.inner.policy.lock().await;
        let addresses =
            addresses.iter().map(|address| sender::normalize_address(address)).collect::<Vec<_>>();
        self.store(move |store| store.set_protected(&addresses, protected)).await?;
        self.emit(EngineEvent::SendersChanged);
        Ok(())
    }

    pub async fn set_sender_pinned(&self, key: String, pinned: bool) -> Result<()> {
        self.store(move |store| store.set_pinned(&key, pinned)).await?;
        self.emit(EngineEvent::SendersChanged);
        Ok(())
    }

    pub async fn open_message(&self, id: MessageId) -> Result<OpenedMessage> {
        let (message, cached) =
            self.store(move |store| Ok((store.message(id)?, store.body(id)?))).await?;
        // Lo ya leído y guardado se abre sin esperar turno.
        if let Some(content) = cached.filter(|_| message.seen) {
            return Ok(OpenedMessage { message, content });
        }
        let locks = self.locks(message.account_id).await;
        let _session = locks.session.lock().await;
        let (mut message, cached) =
            self.store(move |store| Ok((store.message(id)?, store.body(id)?))).await?;
        if let Some(content) = cached.as_ref().filter(|_| message.seen).cloned() {
            return Ok(OpenedMessage { message, content });
        }
        let remote = self.open_message_remote(&message, cached.as_ref()).await;
        self.note_auth(message.account_id, remote.as_ref().err().map(|err| err.code)).await;
        let (content, seen) = match remote {
            Ok(value) => value,
            Err(err) if err.code == ErrorCode::UidValidityChanged => return Err(err),
            Err(err) => (cached.ok_or(err)?, false),
        };
        message.seen |= seen;
        Ok(OpenedMessage { message, content })
    }

    async fn open_message_remote(
        &self,
        message: &MessageRow,
        cached: Option<&RenderedMessage>,
    ) -> Result<(RenderedMessage, bool)> {
        let (mut session, _, status) = self.connect(message.account_id).await?;
        self.check_epoch(message.account_id, status.uid_validity).await?;
        let id = message.id;
        let content = match cached {
            Some(content) => content.clone(),
            None => {
                let raw = session.fetch_raw(message.uid).await?;
                let renderer = self.inner.deps.renderer.clone();
                let content = blocking(move || renderer.render(&raw)).await?;
                let saved = content.clone();
                self.store(move |store| store.put_body(id, &saved)).await?;
                content
            }
        };
        let seen = if message.seen {
            true
        } else {
            let marked = session.set_seen(&[message.uid], true).await;
            self.note_auth(message.account_id, marked.as_ref().err().map(|err| err.code)).await;
            marked.is_ok() && self.store(move |store| store.set_seen(&[id], true)).await.is_ok()
        };
        if seen && !message.seen {
            self.emit(EngineEvent::SendersChanged);
        }
        Ok((content, seen))
    }

    pub async fn load_remote_images(&self, id: MessageId) -> Result<String> {
        let opened = self.open_message(id).await?;
        let mut urls = opened.content.remote_images.into_iter();
        let mut requests = tokio::task::JoinSet::new();
        let launch = |requests: &mut tokio::task::JoinSet<_>, url: String| {
            let web = self.inner.deps.web.clone();
            requests.spawn(async move { web.fetch_image(&url).await });
        };
        for url in urls.by_ref().take(6) {
            launch(&mut requests, url);
        }
        let mut images = Vec::new();
        while let Some(result) = requests.join_next().await {
            if let Ok(Ok(image)) = result {
                images.push(image);
            }
            if let Some(url) = urls.next() {
                launch(&mut requests, url);
            }
        }
        let renderer = self.inner.deps.renderer.clone();
        blocking(move || Ok(renderer.with_images(&opened.content.html, &images))).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use altrbox_core::fakes::*;

    #[tokio::test]
    async fn store_runs_on_blocking_pool() {
        let engine = Engine::start(
            Deps {
                store: Arc::new(FakeStore::default()),
                mail: Arc::new(FakeMail::default()),
                secrets: Arc::new(FakeSecrets::default()),
                renderer: Arc::new(FakeRenderer),
                web: Arc::new(FakeWeb::default()),
                clock: Arc::new(FakeClock::default()),
            },
            EngineConfig::default(),
        )
        .await
        .unwrap();
        let caller = std::thread::current().id();
        let worker = engine
            .store(|store| {
                store.list_accounts()?;
                Ok(std::thread::current().id())
            })
            .await
            .unwrap();
        assert_ne!(caller, worker);
        engine.shutdown().await;
    }
}
