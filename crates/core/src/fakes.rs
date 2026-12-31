//! In-memory versions for testing without network, disk or keychain.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI64, Ordering},
};

use async_trait::async_trait;

use crate::{AltrboxError, ErrorCode, Result, ports::*, sender, types::*};

fn not_found() -> AltrboxError {
    AltrboxError::new(ErrorCode::NotFound, "not found")
}

// ---------- Clock ----------

#[derive(Default)]
pub struct FakeClock(AtomicI64);

impl FakeClock {
    pub fn at(now: i64) -> Self {
        Self(AtomicI64::new(now))
    }
    pub fn advance(&self, seconds: i64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

// ---------- Keychain ----------

#[derive(Default)]
pub struct FakeSecrets(Mutex<HashMap<String, Secret>>);

impl SecretStore for FakeSecrets {
    fn set(&self, email: &str, password: &Secret) -> Result<()> {
        self.0.lock().unwrap().insert(email.into(), password.clone());
        Ok(())
    }
    fn get(&self, email: &str) -> Result<Secret> {
        self.0.lock().unwrap().get(email).cloned().ok_or_else(not_found)
    }
    fn delete(&self, email: &str) -> Result<()> {
        self.0.lock().unwrap().remove(email);
        Ok(())
    }
}

// ---------- Content and web ----------

/// Returns the message as text inside `<p>`.
#[derive(Default)]
pub struct FakeRenderer;

impl ContentRenderer for FakeRenderer {
    fn render(&self, raw: &[u8]) -> Result<RenderedMessage> {
        Ok(RenderedMessage {
            html: format!("<p>{}</p>", String::from_utf8_lossy(raw)),
            remote_images: vec![],
            attachments: vec![],
        })
    }
    fn with_images(&self, html: &str, images: &[FetchedImage]) -> String {
        format!("{html}<!-- {} images -->", images.len())
    }
}

/// `one_click` works except for the URLs in `failing`. Records the calls.
#[derive(Default)]
pub struct FakeWeb {
    pub failing: Mutex<BTreeSet<String>>,
    pub calls: Mutex<Vec<String>>,
}

#[async_trait]
impl WebActions for FakeWeb {
    fn unsubscribe_method(&self, headers: &UnsubscribeHeaders) -> UnsubscribeMethod {
        let url = headers.list_unsubscribe.trim_matches(|c| c == '<' || c == '>').to_owned();
        let domain = url.split('/').nth(2).unwrap_or_default().to_owned();
        if let Some(address) = url.strip_prefix("mailto:") {
            UnsubscribeMethod::Mail { address: address.into() }
        } else if headers.list_unsubscribe_post.is_some() && headers.dkim_pass {
            UnsubscribeMethod::OneClick { url, domain }
        } else {
            UnsubscribeMethod::Browser { url, domain }
        }
    }
    async fn one_click_unsubscribe(&self, url: &str) -> Result<()> {
        self.calls.lock().unwrap().push(url.into());
        if self.failing.lock().unwrap().contains(url) {
            return Err(AltrboxError::new(ErrorCode::Network, "simulated failure"));
        }
        Ok(())
    }
    async fn fetch_image(&self, url: &str) -> Result<FetchedImage> {
        self.calls.lock().unwrap().push(url.into());
        Ok(FetchedImage { url: url.into(), mime: "image/png".into(), bytes: vec![1] })
    }
}

// ---------- Mail ----------

pub struct FakeMailbox {
    pub password: String,
    pub uid_validity: u32,
    pub messages: BTreeMap<u32, RemoteMessage>,
    pub trash: Vec<RemoteMessage>,
    /// Those not in primary.
    pub categories: HashMap<u32, Category>,
    /// UIDs of each label.
    pub labels: BTreeMap<String, BTreeSet<u32>>,
    pub supports_move: bool,
    /// Errors the next calls will return, in order. `None` lets one through.
    pub script: Vec<Option<ErrorCode>>,
    /// If `true`, the next `move_to_trash` moves the messages and then drops the connection.
    pub drop_after_move: bool,
    pub calls: Vec<String>,
}

/// One mailbox per address. Cloning shares the state.
#[derive(Clone, Default)]
pub struct FakeMail(pub Arc<Mutex<HashMap<String, FakeMailbox>>>);

impl FakeMail {
    pub fn with_mailbox(self, email: &str, messages: Vec<RemoteMessage>) -> Self {
        self.0.lock().unwrap().insert(
            email.into(),
            FakeMailbox {
                password: "clave".into(),
                uid_validity: 1,
                messages: messages.into_iter().map(|m| (m.uid, m)).collect(),
                trash: vec![],
                categories: HashMap::new(),
                labels: BTreeMap::new(),
                supports_move: true,
                script: vec![],
                drop_after_move: false,
                calls: vec![],
            },
        );
        self
    }
    pub fn edit<T>(&self, email: &str, change: impl FnOnce(&mut FakeMailbox) -> T) -> T {
        change(self.0.lock().unwrap().get_mut(email).expect("simulated mailbox"))
    }
}

struct FakeSession {
    mail: FakeMail,
    email: String,
}

impl FakeSession {
    fn call<T>(&self, name: &str, run: impl FnOnce(&mut FakeMailbox) -> Result<T>) -> Result<T> {
        self.mail.edit(&self.email, |mailbox| {
            mailbox.calls.push(name.into());
            if !mailbox.script.is_empty()
                && let Some(code) = mailbox.script.remove(0)
            {
                return Err(AltrboxError::new(code, "simulated failure"));
            }
            run(mailbox)
        })
    }
}

#[async_trait]
impl MailConnector for FakeMail {
    async fn connect(&self, credentials: &Credentials) -> Result<Box<dyn MailSession>> {
        let session = FakeSession { mail: self.clone(), email: credentials.email.clone() };
        if !self.0.lock().unwrap().contains_key(&credentials.email) {
            return Err(AltrboxError::new(ErrorCode::AuthFailed, "unknown account"));
        }
        session.call("connect", |mailbox| {
            if mailbox.password == credentials.password.expose() {
                Ok(())
            } else {
                Err(AltrboxError::new(ErrorCode::AuthFailed, "wrong password"))
            }
        })?;
        Ok(Box::new(session))
    }
}

#[async_trait]
impl MailSession for FakeSession {
    async fn folders(&mut self) -> Result<MailFolders> {
        self.call("folders", |_| {
            Ok(MailFolders { all_mail: "[Gmail]/Todos".into(), trash: "[Gmail]/Papelera".into() })
        })
    }
    async fn open_all_mail(&mut self, _folder: &str) -> Result<MailboxStatus> {
        self.call("open_all_mail", |m| {
            Ok(MailboxStatus {
                uid_validity: m.uid_validity,
                uid_next: m.messages.keys().last().map_or(1, |uid| uid + 1),
                exists: m.messages.len() as u32,
            })
        })
    }
    async fn list_uids(&mut self, first: u32, last: u32) -> Result<Vec<u32>> {
        self.call("list_uids", |m| {
            if first > last {
                return Ok(vec![]);
            }
            Ok(m.messages.range(first..=last).map(|(uid, _)| *uid).collect())
        })
    }
    async fn fetch_headers(&mut self, uids: &[u32]) -> Result<Vec<RemoteMessage>> {
        self.call("fetch_headers", |m| {
            Ok(uids.iter().filter_map(|uid| m.messages.get(uid).cloned()).collect())
        })
    }
    async fn fetch_flags(&mut self, uids: &[u32]) -> Result<Vec<RemoteFlags>> {
        self.call("fetch_flags", |m| {
            Ok(uids
                .iter()
                .filter_map(|uid| m.messages.get(uid))
                .map(|m| RemoteFlags {
                    uid: m.uid,
                    seen: m.seen,
                    flagged: m.flagged,
                    in_inbox: m.in_inbox,
                    outgoing: m.outgoing,
                })
                .collect())
        })
    }
    async fn categories(&mut self, first: u32, last: u32) -> Result<HashMap<u32, Category>> {
        self.call("categories", |m| {
            let mut found = m.categories.clone();
            found.retain(|uid, _| (first..=last).contains(uid));
            Ok(found)
        })
    }
    async fn fetch_raw(&mut self, uid: u32) -> Result<Vec<u8>> {
        self.call("fetch_raw", |m| {
            m.messages.get(&uid).map(|m| m.subject.clone().into_bytes()).ok_or_else(not_found)
        })
    }
    async fn set_seen(&mut self, uids: &[u32], seen: bool) -> Result<()> {
        self.call("set_seen", |m| {
            for uid in uids {
                if let Some(message) = m.messages.get_mut(uid) {
                    message.seen = seen;
                }
            }
            Ok(())
        })
    }
    async fn set_in_inbox(&mut self, uids: &[u32], in_inbox: bool) -> Result<()> {
        self.call("set_in_inbox", |m| {
            for uid in uids {
                if let Some(message) = m.messages.get_mut(uid) {
                    message.in_inbox = in_inbox;
                }
            }
            Ok(())
        })
    }
    async fn move_to_trash(&mut self, uids: &[u32], _trash: &str) -> Result<()> {
        self.call("move_to_trash", |m| {
            if !m.supports_move {
                return Err(AltrboxError::new(ErrorCode::Unsupported, "no MOVE"));
            }
            let moved: Vec<_> = uids.iter().filter_map(|uid| m.messages.remove(uid)).collect();
            m.trash.extend(moved);
            if std::mem::take(&mut m.drop_after_move) {
                return Err(AltrboxError::new(ErrorCode::Network, "simulated disconnect"));
            }
            Ok(())
        })
    }
    async fn labels(&mut self) -> Result<Vec<String>> {
        self.call("labels", |m| Ok(m.labels.keys().cloned().collect()))
    }
    async fn create_label(&mut self, name: &str) -> Result<()> {
        self.call("create_label", |m| {
            m.labels.insert(name.into(), BTreeSet::new());
            Ok(())
        })
    }
    async fn add_label(&mut self, uids: &[u32], name: &str) -> Result<()> {
        self.call("add_label", |m| {
            let present = uids.iter().filter(|uid| m.messages.contains_key(uid));
            m.labels.get_mut(name).ok_or_else(not_found)?.extend(present);
            Ok(())
        })
    }
}

// ---------- Store ----------

#[derive(Clone)]
struct Saved {
    row: MessageRow,
    gmail_id: u64,
    /// Newly arrived: no rule has looked at it yet.
    queued: bool,
    category: Option<Category>,
    unsubscribe: Option<UnsubscribeHeaders>,
}

struct SavedOperation {
    operation: Operation,
    include_flagged: bool,
    items: Vec<OperationItem>,
}

#[derive(Default)]
struct Data {
    next_id: i64,
    accounts: BTreeMap<AccountId, Account>,
    sync: HashMap<AccountId, SyncState>,
    messages: BTreeMap<MessageId, Saved>,
    bodies: HashMap<MessageId, RenderedMessage>,
    operations: BTreeMap<OperationId, SavedOperation>,
    unsubscribed: HashMap<(AccountId, String), i64>,
    protected: BTreeSet<String>,
    pinned: BTreeSet<String>,
    rules: BTreeMap<RuleId, Rule>,
    /// Messages Altrbox sent to the trash, by their Gmail identifier.
    trashed: BTreeSet<(AccountId, u64)>,
}

#[derive(Default)]
pub struct FakeStore(Mutex<Data>);

fn key_of(address: &str, group_by: GroupBy) -> String {
    match group_by {
        GroupBy::Address => address.to_owned(),
        GroupBy::Domain => sender::domain_key(address),
    }
}

fn in_accounts(accounts: Option<&[AccountId]>, id: AccountId) -> bool {
    accounts.is_none_or(|ids| ids.contains(&id))
}

impl Data {
    fn id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }
    /// Visible ones, newest to oldest.
    fn visible(
        &self,
        accounts: Option<&[AccountId]>,
        inbox_only: bool,
        category: Option<Category>,
        since: Option<i64>,
    ) -> Vec<&Saved> {
        let hidden: BTreeSet<MessageId> = self
            .operations
            .values()
            .filter(|o| o.operation.state.hides_messages())
            .flat_map(|o| &o.items)
            .filter(|i| i.state == ItemState::Pending)
            .map(|i| i.message_id)
            .collect();
        let mut rows: Vec<_> = self
            .messages
            .values()
            .filter(|m| in_accounts(accounts, m.row.account_id))
            .filter(|m| !inbox_only || m.row.in_inbox)
            .filter(|m| category.is_none() || m.category == category)
            .filter(|m| since.is_none_or(|since| m.row.date >= since))
            .filter(|m| !hidden.contains(&m.row.id))
            .collect();
        rows.sort_by_key(|m| std::cmp::Reverse((m.row.date, m.row.uid, m.row.id)));
        rows
    }
    /// Sorted groups, without applying the search.
    fn group(&self, q: &SenderQuery, by: GroupBy) -> Vec<SenderGroup> {
        let mut groups: BTreeMap<String, SenderGroup> = BTreeMap::new();
        for m in self.visible(q.account_ids.as_deref(), q.inbox_only, q.category, q.since) {
            let key = key_of(&m.row.address, by);
            let g = groups.entry(key.clone()).or_insert_with(|| SenderGroup {
                pinned: self.pinned.contains(&key),
                key,
                name: m.row.name.clone(),
                addresses: vec![],
                count: 0,
                unread: 0,
                size_bytes: 0,
                last_date: m.row.date,
                can_unsubscribe: false,
                transactional: false,
                protected: false,
                unsubscribe_requested_at: None,
                per_account: vec![],
                subgroups: vec![],
            });
            g.count += 1;
            g.unread += u32::from(!m.row.seen);
            g.size_bytes += u64::from(m.row.size);
            g.can_unsubscribe |= m.unsubscribe.is_some();
            g.transactional |= m.row.transactional;
            g.protected |= self.protected.contains(&m.row.address);
            g.unsubscribe_requested_at = g
                .unsubscribe_requested_at
                .max(self.unsubscribed.get(&(m.row.account_id, m.row.address.clone())).copied());
            if let Err(at) = g.addresses.binary_search(&m.row.address) {
                g.addresses.insert(at, m.row.address.clone());
            }
            match g.per_account.binary_search_by_key(&m.row.account_id, |a| a.account_id) {
                Ok(at) => g.per_account[at].count += 1,
                Err(at) => g
                    .per_account
                    .insert(at, AccountCount { account_id: m.row.account_id, count: 1 }),
            }
        }
        let mut groups: Vec<_> = groups.into_values().collect();
        groups.sort_by(|a, b| {
            let name = |g: &SenderGroup| g.name.as_ref().unwrap_or(&g.key).to_lowercase();
            let order = match q.sort {
                SenderSort::Count => a.count.cmp(&b.count),
                SenderSort::Size => a.size_bytes.cmp(&b.size_bytes),
                SenderSort::LastDate => a.last_date.cmp(&b.last_date),
                SenderSort::Name => name(a).cmp(&name(b)),
            };
            let order = if q.descending { order.reverse() } else { order };
            b.pinned.cmp(&a.pinned).then(order).then_with(|| a.key.cmp(&b.key))
        });
        groups
    }
    fn operation(&mut self, id: OperationId) -> Result<&mut SavedOperation> {
        self.operations.get_mut(&id).ok_or_else(not_found)
    }
    fn drop_account_items(&mut self, account: AccountId) -> Vec<OperationId> {
        let mut affected = vec![];
        for (id, saved) in &mut self.operations {
            if !saved.operation.state.hides_messages() {
                continue;
            }
            let mut touched = false;
            for item in &mut saved.items {
                if item.account_id == account && item.state == ItemState::Pending {
                    item.state = ItemState::Skipped;
                    touched = true;
                }
            }
            if touched {
                affected.push(*id);
                if saved.items.iter().all(|i| i.state != ItemState::Pending) {
                    saved.operation.state = OperationState::Cancelled;
                }
                saved.recount();
            }
        }
        self.messages.retain(|_, m| m.row.account_id != account);
        let messages = &self.messages;
        self.bodies.retain(|id, _| messages.contains_key(id));
        self.sync.remove(&account);
        affected
    }
}

impl SavedOperation {
    fn recount(&mut self) {
        let count = |state| self.items.iter().filter(|i| i.state == state).count() as u32;
        let (moved, failed, skipped) =
            (count(ItemState::Moved), count(ItemState::Failed), count(ItemState::Skipped));
        self.operation.moved = moved;
        self.operation.failed = failed;
        self.operation.skipped = skipped;
    }
}

fn page<T>(items: Vec<T>, offset: u32, limit: u32) -> Vec<T> {
    items.into_iter().skip(offset as usize).take(limit as usize).collect()
}

impl Store for FakeStore {
    fn add_account(&self, new: &NewAccount) -> Result<Account> {
        let mut d = self.0.lock().unwrap();
        if d.accounts.values().any(|a| a.email == new.email) {
            return Err(AltrboxError::new(ErrorCode::AlreadyExists, "duplicate account"));
        }
        let account = Account {
            id: d.id(),
            email: new.email.clone(),
            host: new.host.clone(),
            port: new.port,
            status: AccountStatus::Ok,
            folders: Some(new.folders.clone()),
        };
        d.accounts.insert(account.id, account.clone());
        Ok(account)
    }
    fn list_accounts(&self) -> Result<Vec<Account>> {
        Ok(self.0.lock().unwrap().accounts.values().cloned().collect())
    }
    fn account(&self, id: AccountId) -> Result<Account> {
        self.0.lock().unwrap().accounts.get(&id).cloned().ok_or_else(not_found)
    }
    fn set_account_status(&self, id: AccountId, status: AccountStatus) -> Result<()> {
        self.0.lock().unwrap().accounts.get_mut(&id).ok_or_else(not_found)?.status = status;
        Ok(())
    }
    fn set_account_folders(&self, id: AccountId, folders: &MailFolders) -> Result<()> {
        self.0.lock().unwrap().accounts.get_mut(&id).ok_or_else(not_found)?.folders =
            Some(folders.clone());
        Ok(())
    }
    fn remove_account(&self, id: AccountId) -> Result<Vec<OperationId>> {
        let mut d = self.0.lock().unwrap();
        d.accounts.remove(&id).ok_or_else(not_found)?;
        d.unsubscribed.retain(|(account, _), _| *account != id);
        d.trashed.retain(|(account, _)| *account != id);
        Ok(d.drop_account_items(id))
    }

    fn sync_state(&self, id: AccountId) -> Result<SyncState> {
        Ok(self.0.lock().unwrap().sync.get(&id).copied().unwrap_or_default())
    }
    fn save_batch(&self, id: AccountId, batch: &[RemoteMessage], state: &SyncState) -> Result<()> {
        let mut d = self.0.lock().unwrap();
        if !d.accounts.contains_key(&id) {
            return Err(not_found());
        }
        for m in batch.iter().filter(|m| !m.outgoing) {
            let existing = d
                .messages
                .values()
                .find(|s| s.row.account_id == id && s.row.uid == m.uid)
                .map(|s| (s.row.id, s.category, s.queued));
            let row = MessageRow {
                id: existing.map_or_else(|| d.id(), |(id, ..)| id),
                account_id: id,
                uid: m.uid,
                address: sender::normalize_address(&m.from_address),
                name: m.from_name.clone(),
                subject: m.subject.clone(),
                date: m.date,
                size: m.size,
                seen: m.seen,
                flagged: m.flagged,
                in_inbox: m.in_inbox,
                transactional: sender::looks_transactional(&m.subject),
            };
            let (category, queued) = match existing {
                Some((_, category, queued)) => (category, queued),
                None => (None, state.backfill_done && !d.trashed.contains(&(id, m.gmail_id))),
            };
            let unsubscribe = m.unsubscribe.clone();
            let saved = Saved { row, gmail_id: m.gmail_id, queued, category, unsubscribe };
            d.messages.insert(saved.row.id, saved);
        }
        d.sync.insert(id, *state);
        Ok(())
    }
    fn update_flags(&self, id: AccountId, flags: &[RemoteFlags]) -> Result<u32> {
        let mut d = self.0.lock().unwrap();
        let mut changed = 0;
        d.messages.retain(|_, m| {
            let Some(f) = flags.iter().find(|f| m.row.account_id == id && f.uid == m.row.uid)
            else {
                return true;
            };
            let new = (f.seen, f.flagged, f.in_inbox);
            if f.outgoing || (m.row.seen, m.row.flagged, m.row.in_inbox) != new {
                changed += 1;
            }
            (m.row.seen, m.row.flagged, m.row.in_inbox) = new;
            !f.outgoing
        });
        Ok(changed)
    }
    fn set_categories(
        &self,
        id: AccountId,
        first: u32,
        last: u32,
        categories: &HashMap<u32, Category>,
    ) -> Result<u32> {
        let mut d = self.0.lock().unwrap();
        let mut changed = 0;
        for m in d.messages.values_mut() {
            if m.row.account_id == id && (first..=last).contains(&m.row.uid) {
                let new = Some(categories.get(&m.row.uid).copied().unwrap_or(Category::Primary));
                changed += u32::from(m.category != new);
                m.category = new;
            }
        }
        Ok(changed)
    }
    fn remove_missing(&self, id: AccountId, first: u32, last: u32, present: &[u32]) -> Result<u32> {
        let mut d = self.0.lock().unwrap();
        let before = d.messages.len();
        d.messages.retain(|_, m| {
            m.row.account_id != id
                || !(first..=last).contains(&m.row.uid)
                || present.contains(&m.row.uid)
        });
        Ok((before - d.messages.len()) as u32)
    }
    fn reset_account(&self, id: AccountId) -> Result<Vec<OperationId>> {
        Ok(self.0.lock().unwrap().drop_account_items(id))
    }

    fn list_senders(&self, q: &SenderQuery) -> Result<SenderPage> {
        let d = self.0.lock().unwrap();
        let mut groups = d.group(q, q.group_by);
        if q.suggested {
            groups.retain(sender::is_suggestion);
        }
        if let Some(text) =
            q.search.as_ref().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty())
        {
            groups.retain(|g| {
                g.name.as_ref().is_some_and(|n| n.to_lowercase().contains(&text))
                    || g.addresses.iter().any(|a| a.contains(&text))
            });
        }
        let (total_groups, total_messages) =
            (groups.len() as u32, groups.iter().map(|g| g.count).sum());
        let mut groups = page(groups, q.offset, q.limit);
        if q.group_by == GroupBy::Domain {
            sender::nest_addresses(&mut groups, d.group(q, GroupBy::Address));
        }
        Ok(SenderPage { groups, total_groups, total_messages })
    }
    fn list_messages(&self, q: &MessageQuery) -> Result<MessagePage> {
        let d = self.0.lock().unwrap();
        let found = sender::message_filter(q.search.as_ref());
        let rows: Vec<_> = d
            .visible(q.account_ids.as_deref(), q.inbox_only, q.category, q.since)
            .into_iter()
            .filter(|m| q.key.as_ref().is_none_or(|key| key_of(&m.row.address, q.group_by) == *key))
            .filter(|m| found(&m.row))
            .map(|m| m.row.clone())
            .collect();
        Ok(MessagePage { total: rows.len() as u32, messages: page(rows, q.offset, q.limit) })
    }
    fn count_messages(&self, scopes: &[MailScope]) -> Result<Vec<u32>> {
        let d = self.0.lock().unwrap();
        let count = |s: &MailScope| {
            d.visible(s.account_ids.as_deref(), s.inbox_only, s.category, s.since).len() as u32
        };
        Ok(scopes.iter().map(count).collect())
    }
    fn message(&self, id: MessageId) -> Result<MessageRow> {
        self.0.lock().unwrap().messages.get(&id).map(|m| m.row.clone()).ok_or_else(not_found)
    }
    fn set_seen(&self, ids: &[MessageId], seen: bool) -> Result<()> {
        let mut data = self.0.lock().unwrap();
        for id in ids {
            if let Some(message) = data.messages.get_mut(id) {
                message.row.seen = seen;
            }
        }
        Ok(())
    }
    fn set_in_inbox(&self, ids: &[MessageId], in_inbox: bool) -> Result<()> {
        let mut data = self.0.lock().unwrap();
        for id in ids {
            if let Some(message) = data.messages.get_mut(id) {
                message.row.in_inbox = in_inbox;
            }
        }
        Ok(())
    }
    fn body(&self, id: MessageId) -> Result<Option<RenderedMessage>> {
        Ok(self.0.lock().unwrap().bodies.get(&id).cloned())
    }
    fn put_body(&self, id: MessageId, body: &RenderedMessage) -> Result<()> {
        self.0.lock().unwrap().bodies.insert(id, body.clone());
        Ok(())
    }

    fn select_trash_targets(&self, s: &TrashSelection) -> Result<TrashTargets> {
        let d = self.0.lock().unwrap();
        let mut out = TrashTargets::default();
        let mut seen_per_key: HashMap<String, u32> = HashMap::new();
        let found = sender::message_filter(s.search.as_ref());
        for m in d.visible(s.account_ids.as_deref(), s.inbox_only, s.category, s.since) {
            if !found(&m.row) {
                continue;
            }
            let picked = s.target.picked().contains(&m.row.id);
            let in_group = match &s.target {
                TrashTarget::Messages { .. } => false,
                TrashTarget::Senders { group_by, keys, scope, .. } => {
                    let key = key_of(&m.row.address, *group_by);
                    keys.contains(&key) && {
                        let seen = seen_per_key.entry(key).or_default();
                        *seen += 1;
                        match scope {
                            TrashScope::All => true,
                            TrashScope::KeepLatest { count } => *seen > *count,
                            TrashScope::OlderThan { date } => m.row.date < *date,
                        }
                    }
                }
            };
            if !picked && !in_group {
            } else if d.protected.contains(&m.row.address) {
                out.skipped_protected += 1;
            } else if m.row.flagged && !picked && !s.includes_flagged() {
                out.skipped_flagged += 1;
            } else {
                out.messages.push(m.row.clone());
            }
        }
        Ok(out)
    }
    fn create_operation(&self, new: &NewOperation) -> Result<Operation> {
        let mut d = self.0.lock().unwrap();
        let items = new
            .message_ids
            .iter()
            .map(|id| {
                let row = &d.messages.get(id).ok_or_else(not_found)?.row;
                Ok(OperationItem {
                    message_id: *id,
                    account_id: row.account_id,
                    uid: row.uid,
                    state: ItemState::Pending,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let operation = Operation {
            id: d.id(),
            state: OperationState::Waiting,
            created_at: new.created_at,
            execute_after: new.execute_after,
            total: items.len() as u32,
            moved: 0,
            failed: 0,
            skipped: 0,
            error: None,
        };
        d.operations.insert(
            operation.id,
            SavedOperation {
                operation: operation.clone(),
                include_flagged: new.include_flagged,
                items,
            },
        );
        Ok(operation)
    }
    fn operation(&self, id: OperationId) -> Result<Operation> {
        Ok(self.0.lock().unwrap().operation(id)?.operation.clone())
    }
    fn list_operations(&self, states: &[OperationState]) -> Result<Vec<Operation>> {
        let d = self.0.lock().unwrap();
        let all = d.operations.values().map(|o| &o.operation);
        Ok(all.filter(|o| states.contains(&o.state)).cloned().collect())
    }
    fn transition_operation(
        &self,
        id: OperationId,
        from: &[OperationState],
        to: OperationState,
        error: Option<&str>,
    ) -> Result<bool> {
        let mut d = self.0.lock().unwrap();
        let operation = &mut d.operation(id)?.operation;
        if !from.contains(&operation.state) {
            return Ok(false);
        }
        operation.state = to;
        operation.error = error.map(Into::into);
        Ok(true)
    }
    fn pending_items(&self, id: OperationId) -> Result<Vec<OperationItem>> {
        let mut d = self.0.lock().unwrap();
        let items = &d.operation(id)?.items;
        Ok(items.iter().filter(|i| i.state == ItemState::Pending).copied().collect())
    }
    fn finish_items(&self, id: OperationId, ids: &[MessageId], state: ItemState) -> Result<()> {
        let mut d = self.0.lock().unwrap();
        let saved = d.operation(id)?;
        saved
            .items
            .iter_mut()
            .filter(|i| ids.contains(&i.message_id))
            .for_each(|i| i.state = state);
        saved.recount();
        if state == ItemState::Moved {
            for id in ids {
                if let Some(message) = d.messages.remove(id) {
                    d.trashed.insert((message.row.account_id, message.gmail_id));
                }
                d.bodies.remove(id);
            }
        }
        Ok(())
    }
    fn skip_ineligible_items(&self, id: OperationId) -> Result<u32> {
        let mut guard = self.0.lock().unwrap();
        let d = &mut *guard;
        let saved = d.operations.get_mut(&id).ok_or_else(not_found)?;
        let mut skipped = 0;
        for item in saved.items.iter_mut().filter(|i| i.state == ItemState::Pending) {
            let Some(m) = d.messages.get(&item.message_id) else { continue };
            if d.protected.contains(&m.row.address) || (m.row.flagged && !saved.include_flagged) {
                item.state = ItemState::Skipped;
                skipped += 1;
            }
        }
        saved.recount();
        Ok(skipped)
    }
    fn retry_failed_items(&self, id: OperationId) -> Result<u32> {
        let mut d = self.0.lock().unwrap();
        let saved = d.operation(id)?;
        let mut retried = 0;
        for item in saved.items.iter_mut().filter(|i| i.state == ItemState::Failed) {
            item.state = ItemState::Pending;
            retried += 1;
        }
        saved.recount();
        Ok(retried)
    }

    fn unsubscribe_sources(
        &self,
        account_ids: Option<&[AccountId]>,
        group_by: GroupBy,
        keys: &[String],
    ) -> Result<Vec<UnsubscribeSource>> {
        let d = self.0.lock().unwrap();
        let mut found: BTreeMap<(AccountId, String), UnsubscribeSource> = BTreeMap::new();
        for m in d.visible(account_ids, false, None, None) {
            let Some(headers) = &m.unsubscribe else { continue };
            if keys.contains(&key_of(&m.row.address, group_by)) {
                found.entry((m.row.account_id, m.row.address.clone())).or_insert_with(|| {
                    UnsubscribeSource {
                        account_id: m.row.account_id,
                        address: m.row.address.clone(),
                        name: m.row.name.clone(),
                        headers: headers.clone(),
                    }
                });
            }
        }
        Ok(found.into_values().collect())
    }
    fn record_unsubscribe(&self, result: &UnsubscribeResult, at: i64) -> Result<()> {
        if result.outcome == UnsubscribeOutcome::Requested {
            let key = (result.account_id, result.address.clone());
            self.0.lock().unwrap().unsubscribed.insert(key, at);
        }
        Ok(())
    }
    fn set_protected(&self, addresses: &[String], protected: bool) -> Result<()> {
        let mut d = self.0.lock().unwrap();
        for address in addresses {
            if protected {
                d.protected.insert(address.clone());
            } else {
                d.protected.remove(address);
            }
        }
        Ok(())
    }
    fn set_pinned(&self, key: &str, pinned: bool) -> Result<()> {
        let mut d = self.0.lock().unwrap();
        if pinned {
            d.pinned.insert(key.to_owned());
        } else {
            d.pinned.remove(key);
        }
        Ok(())
    }

    fn list_rules(&self) -> Result<Vec<Rule>> {
        Ok(self.0.lock().unwrap().rules.values().cloned().collect())
    }
    fn save_rule(&self, id: Option<RuleId>, draft: &RuleDraft) -> Result<Rule> {
        let mut d = self.0.lock().unwrap();
        let (id, applied) = match id {
            Some(id) => (id, d.rules.get(&id).ok_or_else(not_found)?.applied),
            None => (d.id(), 0),
        };
        let rule = Rule { id, applied, draft: draft.clone() };
        d.rules.insert(id, rule.clone());
        Ok(rule)
    }
    fn delete_rule(&self, id: RuleId) -> Result<()> {
        self.0.lock().unwrap().rules.remove(&id);
        Ok(())
    }
    fn rule_queue(&self, id: AccountId) -> Result<Vec<MessageRow>> {
        let d = self.0.lock().unwrap();
        let visible = d.visible(Some(&[id]), false, None, None);
        Ok(visible.into_iter().filter(|m| m.queued).map(|m| m.row.clone()).collect())
    }
    fn finish_rules(&self, ids: &[MessageId], applied: &[(RuleId, u32)]) -> Result<()> {
        let mut d = self.0.lock().unwrap();
        for id in ids {
            if let Some(message) = d.messages.get_mut(id) {
                message.queued = false;
            }
        }
        for (id, count) in applied {
            if let Some(rule) = d.rules.get_mut(id) {
                rule.applied += count;
            }
        }
        Ok(())
    }
}
