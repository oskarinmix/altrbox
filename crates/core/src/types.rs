//! Todo lo que cruza a la interfaz se serializa en camelCase. Fechas: segundos Unix en UTC.

use serde::{Deserialize, Serialize};

pub type AccountId = i64;
/// Identificador local de un correo, estable mientras no cambie UIDVALIDITY.
pub type MessageId = i64;
pub type OperationId = i64;
pub type RuleId = i64;

/// Texto secreto. `Debug` no lo muestra y no se puede serializar.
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

// ---------- Cuentas ----------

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

/// Nombres reales de las carpetas, detectados por `\All` y `\Trash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFolders {
    pub all_mail: String,
    pub trash: String,
}

// ---------- Correo remoto ----------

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
    /// `dkim=pass` en un `Authentication-Results` añadido por Google.
    pub dkim_pass: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteMessage {
    pub uid: u32,
    pub gmail_id: u64,
    pub from_name: Option<String>,
    /// Tal como llega; quien la guarda la normaliza con `sender::normalize_address`.
    pub from_address: String,
    pub subject: String,
    /// Fecha de recepción (INTERNALDATE).
    pub date: i64,
    pub size: u32,
    pub seen: bool,
    pub flagged: bool,
    pub in_inbox: bool,
    /// Enviado o borrador que no está en recibidos. No se guarda.
    pub outgoing: bool,
    pub unsubscribe: Option<UnsubscribeHeaders>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteFlags {
    pub uid: u32,
    pub seen: bool,
    pub flagged: bool,
    pub in_inbox: bool,
    /// Enviado o borrador fuera de Recibidos: no se guarda.
    pub outgoing: bool,
}

/// Avance de una cuenta. El análisis va de `highest_uid` hacia abajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncState {
    pub uid_validity: Option<u32>,
    pub highest_uid: Option<u32>,
    pub lowest_uid: Option<u32>,
    pub backfill_done: bool,
    pub last_sync_at: Option<i64>,
}

// ---------- Remitentes y listas ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupBy {
    Address,
    /// Dominio registrable; en correo personal (gmail.com…) se usa la dirección.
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

/// Pestañas de Gmail. Cada correo está en una sola.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    /// Lo que no está en ninguna de las otras.
    Primary,
    Promotions,
    Social,
    Updates,
    Forums,
}

impl Category {
    /// Como la nombra la búsqueda de Gmail (`category:…`). También se guarda así.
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

/// Correos que se ven en una pestaña o categoría.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailScope {
    pub account_ids: Option<Vec<AccountId>>,
    pub inbox_only: bool,
    /// `None`: todas, también lo que aún no está clasificado.
    pub category: Option<Category>,
    /// Solo los recibidos desde esta fecha.
    pub since: Option<i64>,
}

/// `account_ids = None` significa todas las cuentas.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderQuery {
    pub account_ids: Option<Vec<AccountId>>,
    pub group_by: GroupBy,
    pub inbox_only: bool,
    /// `None`: todas, también lo que aún no está clasificado.
    pub category: Option<Category>,
    /// Solo los recibidos desde esta fecha.
    pub since: Option<i64>,
    /// Busca en nombre y dirección, sin distinguir mayúsculas.
    pub search: Option<String>,
    /// Solo los que casi nunca se abren (`sender::is_suggestion`).
    pub suggested: bool,
    pub sort: SenderSort,
    pub descending: bool,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderGroup {
    /// Dirección o dominio. Vacío: remitente desconocido.
    pub key: String,
    /// Nombre del correo más reciente.
    pub name: Option<String>,
    /// Direcciones incluidas, ordenadas.
    pub addresses: Vec<String>,
    pub count: u32,
    pub unread: u32,
    pub size_bytes: u64,
    pub last_date: i64,
    pub can_unsubscribe: bool,
    /// Algún correo parece recibo, factura, pedido o código.
    pub transactional: bool,
    /// Fijado arriba de la lista, sea cual sea el orden.
    pub pinned: bool,
    /// Alguna de sus direcciones está protegida.
    pub protected: bool,
    pub unsubscribe_requested_at: Option<i64>,
    pub per_account: Vec<AccountCount>,
    /// Al agrupar por dominio, sus direcciones si hay más de una, en el orden pedido.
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

/// Correos con todas estas palabras en el asunto o el remitente, o justo los demás.
/// Va en una pieza: perder `exclude` mandaría a la papelera lo contrario de lo pedido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSearch {
    /// Sin palabras no se filtra nada, tampoco con `exclude`.
    pub text: String,
    /// Los que no las contienen todas.
    pub exclude: bool,
}

/// Siempre del más nuevo al más viejo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageQuery {
    pub account_ids: Option<Vec<AccountId>>,
    pub group_by: GroupBy,
    /// `None`: los de todos los remitentes.
    pub key: Option<String>,
    pub inbox_only: bool,
    /// `None`: todas, también lo que aún no está clasificado.
    pub category: Option<Category>,
    /// Solo los recibidos desde esta fecha.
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

// ---------- Contenido ----------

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
    /// HTML limpio. Las imágenes remotas llevan `data-remote-src` en lugar de `src`.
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

// ---------- Papelera ----------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TrashTarget {
    Senders {
        group_by: GroupBy,
        keys: Vec<String>,
        scope: TrashScope,
        include_flagged: bool,
    },
    /// Marcados uno a uno: incluye destacados, porque el usuario los eligió.
    Messages {
        ids: Vec<MessageId>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TrashScope {
    All,
    /// Conserva los `count` más nuevos de cada remitente (cada `key`), sumando cuentas.
    KeepLatest {
        count: u32,
    },
    /// Solo los anteriores a `date`.
    OlderThan {
        date: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashSelection {
    pub account_ids: Option<Vec<AccountId>>,
    pub inbox_only: bool,
    /// `None`: todas, también lo que aún no está clasificado.
    pub category: Option<Category>,
    /// Solo los recibidos desde esta fecha.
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
    /// Parecen recibos, pedidos o códigos. `confirm_trash` los conserva si no se aceptan.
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
    /// Cuántos de `count` parecen recibos, pedidos o códigos.
    pub transactional: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OperationState {
    /// Dentro del plazo para deshacer.
    Waiting,
    /// La app se cerró durante la espera; hay que preguntar.
    Paused,
    Running,
    Done,
    /// Parte se movió y parte falló.
    Partial,
    Failed,
    Undone,
    /// Anulada por el sistema, por ejemplo si cambió UIDVALIDITY.
    Cancelled,
}

impl OperationState {
    /// Sus correos pendientes se ocultan de las listas.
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

/// Código de `ErrorCode` en snake_case, tal como se guarda.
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

// ---------- Etiquetar, archivar y marcar como abiertos ----------

/// Lo mismo que se puede mandar a la papelera. Etiquetar, archivar y marcar no borran nada,
/// así que alcanzan también a destacados y protegidos.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSelection {
    pub account_ids: Option<Vec<AccountId>>,
    pub inbox_only: bool,
    /// `None`: todas, también lo que aún no está clasificado.
    pub category: Option<Category>,
    /// Solo los recibidos desde esta fecha.
    pub since: Option<i64>,
    pub search: Option<MessageSearch>,
    pub target: SelectionTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SelectionTarget {
    Senders { group_by: GroupBy, keys: Vec<String> },
    Messages { ids: Vec<MessageId> },
}

// ---------- Reglas ----------

/// Se aplica a los correos que llegan, en todas las cuentas. También se guarda así, en JSON.
/// `rules::clean_rule` la valida.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleDraft {
    pub enabled: bool,
    /// Direcciones, o dominios con sus subdominios. Basta con uno. Vacío: cualquiera.
    pub senders: Vec<String>,
    pub search: Option<MessageSearch>,
    pub action: RuleAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RuleAction {
    /// Nunca se lleva destacados ni protegidos. Bloquear a un remitente es una regla así.
    Trash {
        /// Conserva lo que parece un recibo, pedido o código.
        keep_transactional: bool,
    },
    /// Hace al menos una de las tres cosas.
    Organize {
        /// Se crea si no existe.
        label: Option<String>,
        archive: bool,
        mark_seen: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: RuleId,
    /// A cuántos correos recién llegados se ha aplicado.
    pub applied: u32,
    #[serde(flatten)]
    pub draft: RuleDraft,
}

/// Lo que haría con los correos que ya están.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePreview {
    /// Sin contar los de `kept`.
    pub total: u32,
    /// Coinciden, pero no irían a la papelera: destacados, protegidos y, si toca, recibos.
    pub kept: u32,
    /// Los más nuevos de `total`, hasta cinco.
    pub samples: Vec<MessageRow>,
}

// ---------- Bajas ----------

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
    /// El servidor del remitente aceptó la petición; no garantiza la baja.
    Requested,
    /// El usuario debe abrir la página.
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

// ---------- Eventos ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EngineEvent {
    SyncProgress {
        account_id: AccountId,
        analyzed: u32,
        total: u32,
        finished: bool,
    },
    /// `error`: por qué terminó la última. Los cortes de red se reintentan solos.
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
