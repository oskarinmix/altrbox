// Mirror of crates/core/src/types.rs. Dates: Unix seconds.

export type AccountStatus = "ok" | "needsReconnect";
export interface Account {
  id: number;
  email: string;
  host: string;
  port: number;
  status: AccountStatus;
}

export type GroupBy = "address" | "domain";
export type SenderSort = "count" | "size" | "lastDate" | "name";
/** Gmail tabs. Each email is in only one; a just-arrived one may not have it yet. */
export type Category = "primary" | "promotions" | "social" | "updates" | "forums";
/** Emails shown in a tab or category. `category: null` means all. */
export interface MailScope {
  accountIds: number[] | null;
  inboxOnly: boolean;
  category: Category | null;
  since: number | null;
}
export interface SenderQuery {
  accountIds: number[] | null;
  groupBy: GroupBy;
  inboxOnly: boolean;
  category: Category | null;
  /** Only those received since this date. */
  since: number | null;
  search: string | null;
  /** Only those that are hardly ever opened. */
  suggested: boolean;
  sort: SenderSort;
  descending: boolean;
  offset: number;
  limit: number;
}
export interface SenderGroup {
  /** Empty: unknown sender. */
  key: string;
  name: string | null;
  addresses: string[];
  count: number;
  unread: number;
  sizeBytes: number;
  lastDate: number;
  canUnsubscribe: boolean;
  transactional: boolean;
  /** Pinned to the top of the list, whatever the order. */
  pinned: boolean;
  protected: boolean;
  unsubscribeRequestedAt: number | null;
  perAccount: { accountId: number; count: number }[];
  /** When grouping by domain, its addresses if more than one, in the requested order. */
  subgroups: SenderGroup[];
}
export interface SenderPage {
  groups: SenderGroup[];
  totalGroups: number;
  totalMessages: number;
}

/** Emails with all these words in the subject or sender; with `exclude`, all the others. */
export interface MessageSearch {
  text: string;
  exclude: boolean;
}
export interface MessageQuery {
  accountIds: number[] | null;
  groupBy: GroupBy;
  /** `null`: those of all senders. */
  key: string | null;
  inboxOnly: boolean;
  category: Category | null;
  since: number | null;
  search: MessageSearch | null;
  offset: number;
  limit: number;
}
export interface MessageRow {
  id: number;
  accountId: number;
  address: string;
  name: string | null;
  subject: string;
  date: number;
  size: number;
  seen: boolean;
  flagged: boolean;
  inInbox: boolean;
  transactional: boolean;
}
export interface MessagePage {
  messages: MessageRow[];
  total: number;
}
export interface OpenedMessage {
  message: MessageRow;
  content: {
    html: string;
    remoteImages: string[];
    attachments: { name: string; mime: string; size: number }[];
  };
}

export type TrashScope =
  | { type: "all" }
  | { type: "keepLatest"; count: number }
  | { type: "olderThan"; date: number };
/** `picked`: emails of other senders chosen one by one. They go too, whatever the scope and even if starred. */
export type TrashTarget =
  | { type: "senders"; groupBy: GroupBy; keys: string[]; scope: TrashScope; includeFlagged: boolean; picked: number[] }
  | { type: "messages"; ids: number[] };
export interface TrashSelection {
  accountIds: number[] | null;
  inboxOnly: boolean;
  category: Category | null;
  since: number | null;
  search: MessageSearch | null;
  target: TrashTarget;
}
/** Labeling, archiving and marking delete nothing: they also reach starred and protected ones. */
export interface MessageSelection {
  accountIds: number[] | null;
  inboxOnly: boolean;
  category: Category | null;
  since: number | null;
  search: MessageSearch | null;
  target: { type: "senders"; groupBy: GroupBy; keys: string[]; picked: number[] } | { type: "messages"; ids: number[] };
}
/** Applied to incoming emails, in all accounts, while Altrbox is open. */
export interface RuleDraft {
  enabled: boolean;
  /** Addresses, or domains with their subdomains. One match is enough. Empty: anyone. */
  senders: string[];
  search: MessageSearch | null;
  action: RuleAction;
}
export type RuleAction =
  /** Never takes starred or protected ones. Blocking a sender is a rule like this. */
  | { type: "trash"; keepTransactional: boolean }
  /** Does at least one of the three things. The label is created if missing. */
  | { type: "organize"; label: string | null; archive: boolean; markSeen: boolean };
export interface Rule extends RuleDraft {
  id: number;
  /** How many incoming emails it has been applied to. */
  applied: number;
}
/** What it would do with the emails already there. */
export interface RulePreview {
  /** Not counting those in `kept`. */
  total: number;
  /** They match, but would not go to trash: starred, protected and, if applicable, receipts. */
  kept: number;
  /** The newest of `total`, up to five. */
  samples: MessageRow[];
}
export interface TrashPreview {
  previewId: string;
  total: number;
  sizeBytes: number;
  senders: { accountId: number; address: string; name: string | null; count: number; transactional: number }[];
  skippedFlagged: number;
  skippedProtected: number;
  /** They look like receipts, orders or codes. Kept unless `acceptTransactional`. */
  transactional: number;
  transactionalSizeBytes: number;
}

export type OperationState =
  | "waiting"
  | "paused"
  | "running"
  | "done"
  | "partial"
  | "failed"
  | "undone"
  | "cancelled";
export interface Operation {
  id: number;
  state: OperationState;
  createdAt: number;
  executeAfter: number;
  total: number;
  moved: number;
  failed: number;
  skipped: number;
  error: ErrorCode | null;
}

export type UnsubscribeMethod =
  | { type: "oneClick"; url: string; domain: string }
  | { type: "browser"; url: string; domain: string }
  | { type: "mail"; address: string }
  | { type: "none" };
export interface UnsubscribePreview {
  previewId: string;
  items: { accountId: number; address: string; name: string | null; method: UnsubscribeMethod }[];
}
export type UnsubscribeOutcome =
  | { type: "requested" }
  | { type: "openBrowser"; url: string; domain: string }
  | { type: "needsMail"; address: string }
  | { type: "failed"; code: ErrorCode };
export interface UnsubscribeResult {
  accountId: number;
  address: string;
  outcome: UnsubscribeOutcome;
}

export type ErrorCode =
  | "auth_failed"
  | "network"
  | "rate_limited"
  | "all_mail_hidden"
  | "unsupported"
  | "uid_validity_changed"
  | "not_found"
  | "already_exists"
  | "preview_expired"
  | "confirmation_required"
  | "invalid_state"
  | "blocked_url"
  | "secrets_unavailable"
  | "invalid_input"
  | "storage"
  | "internal";
/** Shape of every `Backend` rejection. */
export interface AppError {
  code: ErrorCode;
  message: string;
}

export type EngineEvent =
  | { type: "syncProgress"; accountId: number; analyzed: number; total: number; finished: boolean }
  /** `error`: why the last one ended. Network drops are retried automatically. */
  | { type: "syncStatus"; accountId: number; running: boolean; error: ErrorCode | null }
  | { type: "sendersChanged" }
  | { type: "operationChanged"; operation: Operation }
  | { type: "accountStatusChanged"; accountId: number; status: AccountStatus };

export interface Backend {
  /** Tests the connection before saving. */
  addAccount(email: string, password: string): Promise<Account>;
  reconnectAccount(accountId: number, password: string): Promise<void>;
  listAccounts(): Promise<Account[]>;
  removeAccount(accountId: number): Promise<void>;
  /** `false`: there is no keychain and the password is asked on every start. */
  passwordsPersist(): Promise<boolean>;
  syncNow(): Promise<void>;
  listSenders(query: SenderQuery): Promise<SenderPage>;
  listMessages(query: MessageQuery): Promise<MessagePage>;
  openMessage(messageId: number): Promise<OpenedMessage>;
  /** Returns the HTML with the images included. */
  loadRemoteImages(messageId: number): Promise<string>;
  previewTrash(selection: TrashSelection): Promise<TrashPreview>;
  confirmTrash(previewId: string, acceptTransactional: boolean): Promise<Operation>;
  /** The user's Gmail labels. */
  listLabels(accountIds: number[] | null): Promise<string[]>;
  /** Creates the label if missing. Repeating it duplicates nothing. Returns how many emails were labeled. */
  addLabel(selection: MessageSelection, label: string): Promise<number>;
  /** Marks as opened or unopened. Returns how many emails were marked. */
  setSeen(selection: MessageSelection, seen: boolean): Promise<number>;
  /** Archives (`false`) or returns to the Inbox. Returns the emails that changed, so it can be undone. */
  setInInbox(selection: MessageSelection, inInbox: boolean): Promise<number[]>;
  /** How many emails are in each one, in the same order. */
  countMessages(scopes: MailScope[]): Promise<number[]>;
  /** From oldest to newest. */
  listRules(): Promise<Rule[]>;
  /** `ruleId: null` creates one. `invalid_input` if it does not say which emails, does nothing or a sender is not valid. */
  saveRule(ruleId: number | null, draft: RuleDraft): Promise<Rule>;
  deleteRule(ruleId: number): Promise<void>;
  /** Same errors as `saveRule`. Changes nothing. */
  previewRule(draft: RuleDraft): Promise<RulePreview>;
  /** Applies it to the emails already there. Trashing works like other operations, with its undo window. Returns how many emails. */
  applyRule(ruleId: number): Promise<number>;
  /** Valid in `waiting` and `paused`. */
  undoOperation(operationId: number): Promise<Operation>;
  /** Valid in `paused`, `partial` and `failed`. */
  resumeOperation(operationId: number): Promise<Operation>;
  /** Active, paused, partial and failed ones. */
  listOperations(): Promise<Operation[]>;
  previewUnsubscribe(
    accountIds: number[] | null,
    groupBy: GroupBy,
    keys: string[],
  ): Promise<UnsubscribePreview>;
  confirmUnsubscribe(previewId: string): Promise<UnsubscribeResult[]>;
  setSenderProtected(addresses: string[], isProtected: boolean): Promise<void>;
  /** `key`: address or domain. Each one is pinned separately. */
  setSenderPinned(key: string, isPinned: boolean): Promise<void>;
  /** Only http, https and mailto. Opens the system app. */
  openExternal(url: string): Promise<void>;
  onEvent(listener: (event: EngineEvent) => void): Promise<() => void>;
}
