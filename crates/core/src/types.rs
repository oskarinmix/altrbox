//! Everything crossing to the UI is serialized in camelCase. Dates: Unix seconds in UTC.

use serde::{Deserialize, Serialize};

pub type AccountId = i64;
/// Local identifier of a message, stable while UIDVALIDITY does not change.
pub type MessageId = i64;
pub type OperationId = i64;
pub type RuleId = i64;

/// Secret text. `Debug` does not show it and it cannot be serialized.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

// ---------- Accounts ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccountStatus {
    Ok,
    NeedsReconnect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: AccountId,
    pub email: String,
    pub host: String,
    pub port: u16,
    pub status: AccountStatus,
    #[serde(skip)]
    pub folders: Option<MailFolders>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAccount {
    pub email: String,
    pub host: String,
    pub port: u16,
    pub folders: MailFolders,
}

/// Real folder names, detected by `\All` and `\Trash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFolders {
    pub all_mail: String,
    pub trash: String,
}

// ---------- Remote mail ----------

#[derive(Debug, Clone)]
pub struct Credentials {
    pub email: String,
    pub password: Secret,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailboxStatus {
    pub uid_validity: u32,
    pub uid_next: u32,
    pub exists: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeHeaders {
    pub list_unsubscribe: String,
    pub list_unsubscribe_post: Option<String>,
    /// `dkim=pass` in an `Authentication-Results` added by Google.
    pub dkim_pass: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteMessage {
    pub uid: u32,
    pub gmail_id: u64,
    pub from_name: Option<String>,
    /// As received; whoever stores it normalizes it with `sender::normalize_address`.
    pub from_address: String,
    pub subject: String,
    /// Date received (INTERNALDATE).
    pub date: i64,
    pub size: u32,
    pub seen: bool,
    pub flagged: bool,
    pub in_inbox: bool,
    /// Sent or draft that is not in the inbox. Not stored.
    pub outgoing: bool,
    pub unsubscribe: Option<UnsubscribeHeaders>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteFlags {
    pub uid: u32,
    pub seen: bool,
    pub flagged: bool,
    pub in_inbox: bool,
    /// Sent or draft outside the inbox: not stored.
    pub outgoing: bool,
}

/// Progress of an account. The scan goes from `highest_uid` downwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncState {
    pub uid_validity: Option<u32>,
    pub highest_uid: Option<u32>,
    pub lowest_uid: Option<u32>,
    pub backfill_done: bool,
    pub last_sync_at: Option<i64>,
}

// ---------- Senders and lists ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupBy {
    Address,
    /// Registrable domain; for personal mail (gmail.com…) the address is used.
    Domain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SenderSort {
    Count,
    Size,
    LastDate,
    Name,
}

/// Gmail tabs. Each message is in exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    /// What is in none of the others.
    Primary,
    Promotions,
    Social,
    Updates,
    Forums,
}

impl Category {
    /// As Gmail search names it (`category:…`). Also stored this way.
    pub fn name(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Promotions => "promotions",
            Self::Social => "social",
            Self::Updates => "updates",
            Self::Forums => "forums",
        }
    }
}

/// Messages shown in a tab or category.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailScope {
    pub account_ids: Option<Vec<AccountId>>,
    pub inbox_only: bool,
    /// `None`: all, including what is not classified yet.
    pub category: Option<Category>,
    /// Only those received since this date.
    pub since: Option<i64>,
}

/// `account_ids = None` means all accounts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderQuery {
    pub account_ids: Option<Vec<AccountId>>,
    pub group_by: GroupBy,
    pub inbox_only: bool,
    /// `None`: all, including what is not classified yet.
    pub category: Option<Category>,
    /// Only those received since this date.
    pub since: Option<i64>,
    /// Searches name and address, ignoring case.
    pub search: Option<String>,
    /// Only those almost never opened (`sender::is_suggestion`).
    pub suggested: bool,
    pub sort: SenderSort,
    pub descending: bool,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderGroup {
    /// Address or domain. Empty: unknown sender.
    pub key: String,
    /// Name from the most recent message.
    pub name: Option<String>,
    /// Included addresses, sorted.
    pub addresses: Vec<String>,
    pub count: u32,
    pub unread: u32,
    pub size_bytes: u64,
    pub last_date: i64,
    pub can_unsubscribe: bool,
    /// Some message looks like a receipt, invoice, order or code.
    pub transactional: bool,
    /// Pinned to the top of the list, whatever the order.
    pub pinned: bool,
    /// One of its addresses is protected.
    pub protected: bool,
    pub unsubscribe_requested_at: Option<i64>,
    pub per_account: Vec<AccountCount>,
    /// When grouping by domain, its addresses if more than one, in the requested order.
    pub subgroups: Vec<SenderGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountCount {
    pub account_id: AccountId,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderPage {
    pub groups: Vec<SenderGroup>,
    pub total_groups: u32,
    pub total_messages: u32,
}

/// Messages with all these words in the subject or sender, or exactly the others.
/// It comes as one piece: losing `exclude` would trash the opposite of what was asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSearch {
    /// With no words nothing is filtered, even with `exclude`.
    pub text: String,
    /// Those that do not contain them all.
    pub exclude: bool,
}

/// Always from newest to oldest.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageQuery {
    pub account_ids: Option<Vec<AccountId>>,
    pub group_by: GroupBy,
    /// `None`: those of all senders.
    pub key: Option<String>,
    pub inbox_only: bool,
    /// `None`: all, including what is not classified yet.
    pub category: Option<Category>,
    /// Only those received since this date.
    pub since: Option<i64>,
    pub search: Option<MessageSearch>,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRow {
    pub id: MessageId,
    pub account_id: AccountId,
    #[serde(skip)]
    pub uid: u32,
    pub address: String,
    pub name: Option<String>,
    pub subject: String,
    pub date: i64,
    pub size: u32,
    pub seen: bool,
    pub flagged: bool,
    pub in_inbox: bool,
    pub transactional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<MessageRow>,
    pub total: u32,
}

// ---------- Content ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub name: String,
    pub mime: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedMessage {
    /// Clean HTML. Remote images carry `data-remote-src` instead of `src`.
    pub html: String,
    pub remote_images: Vec<String>,
    pub attachments: Vec<AttachmentInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedImage {
    pub url: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedMessage {
    pub message: MessageRow,
    pub content: RenderedMessage,
}

// ---------- Trash ----------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TrashTarget {
    Senders {
        group_by: GroupBy,
        keys: Vec<String>,
        scope: TrashScope,
        include_flagged: bool,
        /// Emails of other senders picked one by one: they go too, whatever the scope
        /// and even if starred.
        picked: Vec<MessageId>,
    },
    /// Picked one by one: includes starred ones, because the user chose them.
    Messages { ids: Vec<MessageId> },
}

impl TrashTarget {
    /// Those the user chose one by one.
    pub fn picked(&self) -> &[MessageId] {
        match self {
            Self::Senders { picked, .. } => picked,
            Self::Messages { ids } => ids,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TrashScope {
    All,
    /// Keeps the `count` newest of each sender (each `key`), across accounts.
    KeepLatest {
        count: u32,
    },
    /// Only those before `date`.
    OlderThan {
        date: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashSelection {
    pub account_ids: Option<Vec<AccountId>>,
    pub inbox_only: bool,
    /// `None`: all, including what is not classified yet.
    pub category: Option<Category>,
    /// Only those received since this date.
    pub since: Option<i64>,
    pub search: Option<MessageSearch>,
    pub target: TrashTarget,
}

impl TrashSelection {
    pub fn includes_flagged(&self) -> bool {
        match &self.target {
            TrashTarget::Senders { include_flagged, .. } => *include_flagged,
            TrashTarget::Messages { .. } => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrashTargets {
    pub messages: Vec<MessageRow>,
    pub skipped_flagged: u32,
    pub skipped_protected: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashPreview {
    pub preview_id: String,
    pub total: u32,
    pub size_bytes: u64,
    pub senders: Vec<TrashPreviewSender>,
    pub skipped_flagged: u32,
    pub skipped_protected: u32,
    /// Look like receipts, orders or codes. `confirm_trash` keeps them unless accepted.
    pub transactional: u32,
    pub transactional_size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashPreviewSender {
    pub account_id: AccountId,
    pub address: String,
    pub name: Option<String>,
    pub count: u32,
    /// How many of `count` look like receipts, orders or codes.
    pub transactional: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OperationState {
    /// Within the undo window.
    Waiting,
    /// The app closed during the wait; the user must be asked.
    Paused,
    Running,
    Done,
    /// Some moved and some failed.
    Partial,
    Failed,
    Undone,
    /// Voided by the system, for example if UIDVALIDITY changed.
    Cancelled,
}

impl OperationState {
    /// Its pending messages are hidden from the lists.
    pub fn hides_messages(self) -> bool {
        matches!(self, Self::Waiting | Self::Paused | Self::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub id: OperationId,
    pub state: OperationState,
    pub created_at: i64,
    pub execute_after: i64,
    pub total: u32,
    pub moved: u32,
    pub failed: u32,
    pub skipped: u32,
    pub error: Option<ErrorCodeText>,
}

/// `ErrorCode` code in snake_case, as stored.
pub type ErrorCodeText = String;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOperation {
    pub message_ids: Vec<MessageId>,
    pub include_flagged: bool,
    pub created_at: i64,
    pub execute_after: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemState {
    Pending,
    Moved,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationItem {
    pub message_id: MessageId,
    pub account_id: AccountId,
    pub uid: u32,
    pub state: ItemState,
}

// ---------- Label, archive and mark as opened ----------

/// The same things that can be trashed. Labeling, archiving and marking delete nothing,
/// so they also reach starred and protected ones.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSelection {
    pub account_ids: Option<Vec<AccountId>>,
    pub inbox_only: bool,
    /// `None`: all, including what is not classified yet.
    pub category: Option<Category>,
    /// Only those received since this date.
    pub since: Option<i64>,
    pub search: Option<MessageSearch>,
    pub target: SelectionTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SelectionTarget {
    Senders {
        group_by: GroupBy,
        keys: Vec<String>,
        /// Emails of other senders picked one by one.
        picked: Vec<MessageId>,
    },
    Messages {
        ids: Vec<MessageId>,
    },
}

// ---------- Rules ----------

/// Applies to arriving messages, in all accounts. Also stored this way, as JSON.
/// `rules::clean_rule` validates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleDraft {
    pub enabled: bool,
    /// Addresses, or domains with their subdomains. One match is enough. Empty: anyone.
    pub senders: Vec<String>,
    pub search: Option<MessageSearch>,
    pub action: RuleAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RuleAction {
    /// Never takes starred or protected ones. Blocking a sender is a rule like this.
    Trash {
        /// Keeps what looks like a receipt, order or code.
        keep_transactional: bool,
    },
    /// Does at least one of the three things.
    Organize {
        /// Created if it does not exist.
        label: Option<String>,
        archive: bool,
        mark_seen: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: RuleId,
    /// How many newly arrived messages it has applied to.
    pub applied: u32,
    #[serde(flatten)]
    pub draft: RuleDraft,
}

/// What it would do with the messages already there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePreview {
    /// Not counting those in `kept`.
    pub total: u32,
    /// They match, but would not go to the trash: starred, protected and, if so set, receipts.
    pub kept: u32,
    /// The newest of `total`, up to five.
    pub samples: Vec<MessageRow>,
}

// ---------- Unsubscribes ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeSource {
    pub account_id: AccountId,
    pub address: String,
    pub name: Option<String>,
    pub headers: UnsubscribeHeaders,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UnsubscribeMethod {
    OneClick { url: String, domain: String },
    Browser { url: String, domain: String },
    Mail { address: String },
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribeItem {
    pub account_id: AccountId,
    pub address: String,
    pub name: Option<String>,
    pub method: UnsubscribeMethod,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribePreview {
    pub preview_id: String,
    pub items: Vec<UnsubscribeItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UnsubscribeOutcome {
    /// The sender's server accepted the request; it does not guarantee the unsubscribe.
    Requested,
    /// The user must open the page.
    OpenBrowser {
        url: String,
        domain: String,
    },
    NeedsMail {
        address: String,
    },
    Failed {
        code: ErrorCode,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribeResult {
    pub account_id: AccountId,
    pub address: String,
    pub outcome: UnsubscribeOutcome,
}

// ---------- Events ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EngineEvent {
    SyncProgress {
        account_id: AccountId,
        analyzed: u32,
        total: u32,
        finished: bool,
    },
    /// `error`: why the last one ended. Network drops are retried on their own.
    SyncStatus {
        account_id: AccountId,
        running: bool,
        error: Option<ErrorCode>,
    },
    SendersChanged,
    OperationChanged {
        operation: Operation,
    },
    AccountStatusChanged {
        account_id: AccountId,
        status: AccountStatus,
    },
}

use crate::error::ErrorCode;
