//! Interfaces between modules. `engine` knows only these, never the implementations.

use std::collections::HashMap;

use async_trait::async_trait;

use crate::{error::Result, types::*};

#[async_trait]
pub trait MailConnector: Send + Sync {
    /// Connects and logs in. `AuthFailed` if the password is rejected.
    async fn connect(&self, credentials: &Credentials) -> Result<Box<dyn MailSession>>;
}

/// One IMAP connection. After a `Network` error the session is discarded.
#[async_trait]
pub trait MailSession: Send {
    /// `AllMailHidden` if the `\All` folder is missing.
    async fn folders(&mut self) -> Result<MailFolders>;
    /// Selects "All Mail". The other methods act on it.
    async fn open_all_mail(&mut self, folder: &str) -> Result<MailboxStatus>;
    /// Existing UIDs in `first..=last`, in ascending order.
    async fn list_uids(&mut self, first: u32, last: u32) -> Result<Vec<u32>>;
    /// Does not mark as read. Skips UIDs that no longer exist.
    async fn fetch_headers(&mut self, uids: &[u32]) -> Result<Vec<RemoteMessage>>;
    async fn fetch_flags(&mut self, uids: &[u32]) -> Result<Vec<RemoteFlags>>;
    /// Category of the UIDs in `first..=last` that are not in primary.
    /// `Unsupported` if Gmail rejects the query.
    async fn categories(&mut self, first: u32, last: u32) -> Result<HashMap<u32, Category>>;
    /// Full message, without marking it as read. `NotFound` if it no longer exists.
    async fn fetch_raw(&mut self, uid: u32) -> Result<Vec<u8>>;
    /// Marks as read or unread. Skips UIDs that no longer exist.
    async fn set_seen(&mut self, uids: &[u32], seen: bool) -> Result<()>;
    /// Archives (`false`) or returns to the inbox. Skips UIDs that no longer exist.
    async fn set_in_inbox(&mut self, uids: &[u32], in_inbox: bool) -> Result<()>;
    /// `UID MOVE`. Never uses EXPUNGE or `\Deleted`; without MOVE returns `Unsupported`.
    async fn move_to_trash(&mut self, uids: &[u32], trash: &str) -> Result<()>;
    /// User labels, without Gmail's folders.
    async fn labels(&mut self) -> Result<Vec<String>>;
    /// `InvalidInput` if Gmail does not accept the name.
    async fn create_label(&mut self, name: &str) -> Result<()>;
    /// Adds an existing label. Skips UIDs that no longer exist.
    async fn add_label(&mut self, uids: &[u32], name: &str) -> Result<()>;
}

pub trait SecretStore: Send + Sync {
    fn set(&self, email: &str, password: &Secret) -> Result<()>;
    /// `NotFound` if no password is stored.
    fn get(&self, email: &str) -> Result<Secret>;
    /// Deleting something that does not exist is not an error.
    fn delete(&self, email: &str) -> Result<()>;
}

pub trait ContentRenderer: Send + Sync {
    fn render(&self, raw: &[u8]) -> Result<RenderedMessage>;
    /// Replaces `data-remote-src` with `src="data:…"` for the images received.
    fn with_images(&self, html: &str, images: &[FetchedImage]) -> String;
}

/// The app's only web connections. Applies the protections in section 6 of the design.
#[async_trait]
pub trait WebActions: Send + Sync {
    fn unsubscribe_method(&self, headers: &UnsubscribeHeaders) -> UnsubscribeMethod;
    async fn one_click_unsubscribe(&self, url: &str) -> Result<()>;
    async fn fetch_image(&self, url: &str) -> Result<FetchedImage>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> i64;
}

/// Synchronous: `engine` calls it from `spawn_blocking`.
/// `store_contract` defines its exact behavior.
pub trait Store: Send + Sync {
    /// `AlreadyExists` if the address is already there.
    fn add_account(&self, account: &NewAccount) -> Result<Account>;
    fn list_accounts(&self) -> Result<Vec<Account>>;
    fn account(&self, id: AccountId) -> Result<Account>;
    fn set_account_status(&self, id: AccountId, status: AccountStatus) -> Result<()>;
    fn set_account_folders(&self, id: AccountId, folders: &MailFolders) -> Result<()>;
    /// Deletes all its data. Its pending items become `Skipped` as in `reset_account`.
    fn remove_account(&self, id: AccountId) -> Result<Vec<OperationId>>;

    fn sync_state(&self, id: AccountId) -> Result<SyncState>;
    /// Saves batch and progress in one transaction. Ignores `outgoing`. Repeating it adds nothing.
    /// With `state.backfill_done`, messages not stored before are new arrivals and
    /// go into `rule_queue`, except those Altrbox already sent to the trash: if they are back,
    /// the user rescued them.
    fn save_batch(&self, id: AccountId, batch: &[RemoteMessage], state: &SyncState) -> Result<()>;
    /// Deletes `outgoing` ones. Returns how many messages changed.
    fn update_flags(&self, id: AccountId, flags: &[RemoteFlags]) -> Result<u32>;
    /// Classifies the stored ones in `first..=last`: those not listed are in primary.
    /// Until then a message has no category. Returns how many changed.
    fn set_categories(
        &self,
        id: AccountId,
        first: u32,
        last: u32,
        categories: &HashMap<u32, Category>,
    ) -> Result<u32>;
    /// Deletes the stored ones in `first..=last` that are not in `present`.
    fn remove_missing(&self, id: AccountId, first: u32, last: u32, present: &[u32]) -> Result<u32>;
    /// After UIDVALIDITY changes: deletes messages and progress. The account's pending items
    /// become `Skipped`; active operations with nothing pending become `Cancelled`.
    /// Returns the affected operations.
    fn reset_account(&self, id: AccountId) -> Result<Vec<OperationId>>;

    fn list_senders(&self, query: &SenderQuery) -> Result<SenderPage>;
    fn list_messages(&self, query: &MessageQuery) -> Result<MessagePage>;
    /// How many visible messages each has, in the same order.
    fn count_messages(&self, scopes: &[MailScope]) -> Result<Vec<u32>>;
    fn message(&self, id: MessageId) -> Result<MessageRow>;
    /// Skips those that no longer exist.
    fn set_seen(&self, ids: &[MessageId], seen: bool) -> Result<()>;
    /// Skips those that no longer exist.
    fn set_in_inbox(&self, ids: &[MessageId], in_inbox: bool) -> Result<()>;
    fn body(&self, id: MessageId) -> Result<Option<RenderedMessage>>;
    fn put_body(&self, id: MessageId, body: &RenderedMessage) -> Result<()>;

    /// Visible messages matching the selection, without protected ones or, if so set, starred ones.
    fn select_trash_targets(&self, selection: &TrashSelection) -> Result<TrashTargets>;
    fn create_operation(&self, operation: &NewOperation) -> Result<Operation>;
    fn operation(&self, id: OperationId) -> Result<Operation>;
    fn list_operations(&self, states: &[OperationState]) -> Result<Vec<Operation>>;
    /// Atomic change. `false` if the current state is not in `from`.
    fn transition_operation(
        &self,
        id: OperationId,
        from: &[OperationState],
        to: OperationState,
        error: Option<&str>,
    ) -> Result<bool>;
    fn pending_items(&self, id: OperationId) -> Result<Vec<OperationItem>>;
    /// `Moved` also deletes the stored message and remembers its `gmail_id`, even after
    /// `reset_account`, so that no rule touches it again if the user rescues it.
    fn finish_items(&self, id: OperationId, ids: &[MessageId], state: ItemState) -> Result<()>;
    /// Turns into `Skipped` the pending ones now protected, or starred if those were not included.
    fn skip_ineligible_items(&self, id: OperationId) -> Result<u32>;
    /// `Failed` goes back to `Pending`.
    fn retry_failed_items(&self, id: OperationId) -> Result<u32>;

    /// Headers of the most recent message that has them, per account and address.
    fn unsubscribe_sources(
        &self,
        account_ids: Option<&[AccountId]>,
        group_by: GroupBy,
        keys: &[String],
    ) -> Result<Vec<UnsubscribeSource>>;
    fn record_unsubscribe(&self, result: &UnsubscribeResult, at: i64) -> Result<()>;
    fn set_protected(&self, addresses: &[String], protected: bool) -> Result<()>;
    /// `key`: address or domain. Each one is pinned separately.
    fn set_pinned(&self, key: &str, pinned: bool) -> Result<()>;

    /// From oldest to newest.
    fn list_rules(&self) -> Result<Vec<Rule>>;
    /// With `id`, changes the existing one and keeps `applied`; `NotFound` if it no longer exists.
    fn save_rule(&self, id: Option<RuleId>, draft: &RuleDraft) -> Result<Rule>;
    /// Deleting one that does not exist is not an error.
    fn delete_rule(&self, id: RuleId) -> Result<()>;
    /// Visible messages of the account that no rule has looked at yet, as listed by
    /// `list_messages`.
    fn rule_queue(&self, id: AccountId) -> Result<Vec<MessageRow>>;
    /// Takes those messages off the queue and adds each rule's matches to it, in one transaction.
    /// Skips messages and rules that no longer exist.
    fn finish_rules(&self, ids: &[MessageId], applied: &[(RuleId, u32)]) -> Result<()>;
}
