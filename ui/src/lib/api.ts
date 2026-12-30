// Espejo de crates/core/src/types.rs. Fechas: segundos Unix.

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
/** Pestañas de Gmail. Cada correo está en una sola; recién llegado puede no tener aún. */
export type Category = "primary" | "promotions" | "social" | "updates" | "forums";
/** Correos que se ven en una pestaña o categoría. `category: null` son todas. */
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
  /** Solo los recibidos desde esta fecha. */
  since: number | null;
  search: string | null;
  /** Solo los que casi nunca se abren. */
  suggested: boolean;
  sort: SenderSort;
  descending: boolean;
  offset: number;
  limit: number;
}
export interface SenderGroup {
  /** Vacío: remitente desconocido. */
  key: string;
  name: string | null;
  addresses: string[];
  count: number;
  unread: number;
  sizeBytes: number;
  lastDate: number;
  canUnsubscribe: boolean;
  transactional: boolean;
  /** Fijado arriba de la lista, sea cual sea el orden. */
  pinned: boolean;
  protected: boolean;
  unsubscribeRequestedAt: number | null;
  perAccount: { accountId: number; count: number }[];
  /** Al agrupar por dominio, sus direcciones si hay más de una, en el orden pedido. */
  subgroups: SenderGroup[];
}
export interface SenderPage {
  groups: SenderGroup[];
  totalGroups: number;
  totalMessages: number;
}

/** Correos con todas estas palabras en el asunto o el remitente; con `exclude`, los demás. */
export interface MessageSearch {
  text: string;
  exclude: boolean;
}
export interface MessageQuery {
  accountIds: number[] | null;
  groupBy: GroupBy;
  /** `null`: los de todos los remitentes. */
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
export type TrashTarget =
  | { type: "senders"; groupBy: GroupBy; keys: string[]; scope: TrashScope; includeFlagged: boolean }
  | { type: "messages"; ids: number[] };
export interface TrashSelection {
  accountIds: number[] | null;
  inboxOnly: boolean;
  category: Category | null;
  since: number | null;
  search: MessageSearch | null;
  target: TrashTarget;
}
/** Etiquetar, archivar y marcar no borran nada: alcanzan también a destacados y protegidos. */
export interface MessageSelection {
  accountIds: number[] | null;
  inboxOnly: boolean;
  category: Category | null;
  since: number | null;
  search: MessageSearch | null;
  target: { type: "senders"; groupBy: GroupBy; keys: string[] } | { type: "messages"; ids: number[] };
}
/** Se aplica a los correos que llegan, en todas las cuentas, mientras Altrbox está abierto. */
export interface RuleDraft {
  enabled: boolean;
  /** Direcciones, o dominios con sus subdominios. Basta con uno. Vacío: cualquiera. */
  senders: string[];
  search: MessageSearch | null;
  action: RuleAction;
}
export type RuleAction =
  /** Nunca se lleva destacados ni protegidos. Bloquear a un remitente es una regla así. */
  | { type: "trash"; keepTransactional: boolean }
  /** Hace al menos una de las tres cosas. La etiqueta se crea si no existe. */
  | { type: "organize"; label: string | null; archive: boolean; markSeen: boolean };
export interface Rule extends RuleDraft {
  id: number;
  /** A cuántos correos recién llegados se ha aplicado. */
  applied: number;
}
/** Lo que haría con los correos que ya están. */
export interface RulePreview {
  /** Sin contar los de `kept`. */
  total: number;
  /** Coinciden, pero no irían a la papelera: destacados, protegidos y, si toca, recibos. */
  kept: number;
  /** Los más nuevos de `total`, hasta cinco. */
  samples: MessageRow[];
}
export interface TrashPreview {
  previewId: string;
  total: number;
  sizeBytes: number;
  senders: { accountId: number; address: string; name: string | null; count: number; transactional: number }[];
  skippedFlagged: number;
  skippedProtected: number;
  /** Parecen recibos, pedidos o códigos. Sin `acceptTransactional` se conservan. */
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
/** Forma de todo rechazo de `Backend`. */
export interface AppError {
  code: ErrorCode;
  message: string;
}

export type EngineEvent =
  | { type: "syncProgress"; accountId: number; analyzed: number; total: number; finished: boolean }
  /** `error`: por qué terminó la última. Los cortes de red se reintentan solos. */
  | { type: "syncStatus"; accountId: number; running: boolean; error: ErrorCode | null }
  | { type: "sendersChanged" }
  | { type: "operationChanged"; operation: Operation }
  | { type: "accountStatusChanged"; accountId: number; status: AccountStatus };

export interface Backend {
  /** Prueba la conexión antes de guardar. */
  addAccount(email: string, password: string): Promise<Account>;
  reconnectAccount(accountId: number, password: string): Promise<void>;
  listAccounts(): Promise<Account[]>;
  removeAccount(accountId: number): Promise<void>;
  /** `false`: no hay llavero y la contraseña se pide en cada inicio. */
  passwordsPersist(): Promise<boolean>;
  syncNow(): Promise<void>;
  listSenders(query: SenderQuery): Promise<SenderPage>;
  listMessages(query: MessageQuery): Promise<MessagePage>;
  openMessage(messageId: number): Promise<OpenedMessage>;
  /** Devuelve el HTML con las imágenes incluidas. */
  loadRemoteImages(messageId: number): Promise<string>;
  previewTrash(selection: TrashSelection): Promise<TrashPreview>;
  confirmTrash(previewId: string, acceptTransactional: boolean): Promise<Operation>;
  /** Etiquetas del usuario en Gmail. */
  listLabels(accountIds: number[] | null): Promise<string[]>;
  /** Crea la etiqueta si no existe. Repetirlo no duplica nada. Devuelve cuántos correos se etiquetaron. */
  addLabel(selection: MessageSelection, label: string): Promise<number>;
  /** Marca como abiertos o no abiertos. Devuelve cuántos correos se marcaron. */
  setSeen(selection: MessageSelection, seen: boolean): Promise<number>;
  /** Archiva (`false`) o devuelve a Recibidos. Devuelve los correos que cambiaron, para poder deshacerlo. */
  setInInbox(selection: MessageSelection, inInbox: boolean): Promise<number[]>;
  /** Cuántos correos hay en cada uno, en el mismo orden. */
  countMessages(scopes: MailScope[]): Promise<number[]>;
  /** De la más antigua a la más nueva. */
  listRules(): Promise<Rule[]>;
  /** `ruleId: null` crea una. `invalid_input` si no dice a qué correos, si no hace nada o si algún remitente no vale. */
  saveRule(ruleId: number | null, draft: RuleDraft): Promise<Rule>;
  deleteRule(ruleId: number): Promise<void>;
  /** Mismos errores que `saveRule`. No cambia nada. */
  previewRule(draft: RuleDraft): Promise<RulePreview>;
  /** La aplica a los correos que ya están. La papelera va como las demás operaciones, con su plazo para deshacer. Devuelve cuántos correos. */
  applyRule(ruleId: number): Promise<number>;
  /** Vale en `waiting` y `paused`. */
  undoOperation(operationId: number): Promise<Operation>;
  /** Vale en `paused`, `partial` y `failed`. */
  resumeOperation(operationId: number): Promise<Operation>;
  /** Activas, en pausa, parciales y fallidas. */
  listOperations(): Promise<Operation[]>;
  previewUnsubscribe(
    accountIds: number[] | null,
    groupBy: GroupBy,
    keys: string[],
  ): Promise<UnsubscribePreview>;
  confirmUnsubscribe(previewId: string): Promise<UnsubscribeResult[]>;
  setSenderProtected(addresses: string[], isProtected: boolean): Promise<void>;
  /** `key`: dirección o dominio. Cada una se fija por separado. */
  setSenderPinned(key: string, isPinned: boolean): Promise<void>;
  /** Solo http, https y mailto. Abre la app del sistema. */
  openExternal(url: string): Promise<void>;
  onEvent(listener: (event: EngineEvent) => void): Promise<() => void>;
}
