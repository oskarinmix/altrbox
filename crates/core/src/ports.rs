//! Interfaces entre módulos. `engine` solo conoce estas, nunca las implementaciones.

use std::collections::HashMap;

use async_trait::async_trait;

use crate::{error::Result, types::*};

#[async_trait]
pub trait MailConnector: Send + Sync {
    /// Conecta e inicia sesión. `AuthFailed` si se rechaza la contraseña.
    async fn connect(&self, credentials: &Credentials) -> Result<Box<dyn MailSession>>;
}

/// Una conexión IMAP. Tras un error `Network` la sesión se descarta.
#[async_trait]
pub trait MailSession: Send {
    /// `AllMailHidden` si no aparece la carpeta `\All`.
    async fn folders(&mut self) -> Result<MailFolders>;
    /// Selecciona "Todos". Los demás métodos actúan sobre ella.
    async fn open_all_mail(&mut self, folder: &str) -> Result<MailboxStatus>;
    /// UID existentes en `first..=last`, en orden ascendente.
    async fn list_uids(&mut self, first: u32, last: u32) -> Result<Vec<u32>>;
    /// No marca como leído. Omite los UID que ya no existen.
    async fn fetch_headers(&mut self, uids: &[u32]) -> Result<Vec<RemoteMessage>>;
    async fn fetch_flags(&mut self, uids: &[u32]) -> Result<Vec<RemoteFlags>>;
    /// Categoría de los UID en `first..=last` que no están en la principal.
    /// `Unsupported` si Gmail rechaza la consulta.
    async fn categories(&mut self, first: u32, last: u32) -> Result<HashMap<u32, Category>>;
    /// Correo completo, sin marcarlo como leído. `NotFound` si ya no existe.
    async fn fetch_raw(&mut self, uid: u32) -> Result<Vec<u8>>;
    /// Marca como leídos o no leídos. Omite los UID que ya no existen.
    async fn set_seen(&mut self, uids: &[u32], seen: bool) -> Result<()>;
    /// Archiva (`false`) o devuelve a Recibidos. Omite los UID que ya no existen.
    async fn set_in_inbox(&mut self, uids: &[u32], in_inbox: bool) -> Result<()>;
    /// `UID MOVE`. Nunca usa EXPUNGE ni `\Deleted`; sin MOVE devuelve `Unsupported`.
    async fn move_to_trash(&mut self, uids: &[u32], trash: &str) -> Result<()>;
    /// Etiquetas del usuario, sin las carpetas de Gmail.
    async fn labels(&mut self) -> Result<Vec<String>>;
    /// `InvalidInput` si Gmail no acepta el nombre.
    async fn create_label(&mut self, name: &str) -> Result<()>;
    /// Añade una etiqueta que ya existe. Omite los UID que ya no existen.
    async fn add_label(&mut self, uids: &[u32], name: &str) -> Result<()>;
}

pub trait SecretStore: Send + Sync {
    fn set(&self, email: &str, password: &Secret) -> Result<()>;
    /// `NotFound` si no hay contraseña guardada.
    fn get(&self, email: &str) -> Result<Secret>;
    /// Borrar algo que no existe no es un error.
    fn delete(&self, email: &str) -> Result<()>;
}

pub trait ContentRenderer: Send + Sync {
    fn render(&self, raw: &[u8]) -> Result<RenderedMessage>;
    /// Sustituye `data-remote-src` por `src="data:…"` en las imágenes recibidas.
    fn with_images(&self, html: &str, images: &[FetchedImage]) -> String;
}

/// Únicas conexiones web de la app. Aplica las protecciones de la sección 6 del diseño.
#[async_trait]
pub trait WebActions: Send + Sync {
    fn unsubscribe_method(&self, headers: &UnsubscribeHeaders) -> UnsubscribeMethod;
    async fn one_click_unsubscribe(&self, url: &str) -> Result<()>;
    async fn fetch_image(&self, url: &str) -> Result<FetchedImage>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> i64;
}

/// Síncrona: `engine` la llama desde `spawn_blocking`.
/// `store_contract` define su comportamiento exacto.
pub trait Store: Send + Sync {
    /// `AlreadyExists` si la dirección ya está.
    fn add_account(&self, account: &NewAccount) -> Result<Account>;
    fn list_accounts(&self) -> Result<Vec<Account>>;
    fn account(&self, id: AccountId) -> Result<Account>;
    fn set_account_status(&self, id: AccountId, status: AccountStatus) -> Result<()>;
    fn set_account_folders(&self, id: AccountId, folders: &MailFolders) -> Result<()>;
    /// Borra todos sus datos. Sus elementos pendientes pasan a `Skipped` como en `reset_account`.
    fn remove_account(&self, id: AccountId) -> Result<Vec<OperationId>>;

    fn sync_state(&self, id: AccountId) -> Result<SyncState>;
    /// Guarda lote y avance en una transacción. Ignora los `outgoing`. Repetirlo no duplica.
    /// Con `state.backfill_done` los correos que no estaban guardados son recién llegados y
    /// quedan en `rule_queue`, salvo los que Altrbox ya mandó a la papelera: si han vuelto es
    /// porque el usuario los rescató.
    fn save_batch(&self, id: AccountId, batch: &[RemoteMessage], state: &SyncState) -> Result<()>;
    /// Borra los `outgoing`. Devuelve cuántos correos cambiaron.
    fn update_flags(&self, id: AccountId, flags: &[RemoteFlags]) -> Result<u32>;
    /// Clasifica los guardados en `first..=last`: los que no figuran son de la principal.
    /// Hasta entonces un correo no tiene categoría. Devuelve cuántos cambiaron.
    fn set_categories(
        &self,
        id: AccountId,
        first: u32,
        last: u32,
        categories: &HashMap<u32, Category>,
    ) -> Result<u32>;
    /// Borra los guardados en `first..=last` que no estén en `present`.
    fn remove_missing(&self, id: AccountId, first: u32, last: u32, present: &[u32]) -> Result<u32>;
    /// Tras cambiar UIDVALIDITY: borra correos y avance. Los elementos pendientes de la cuenta
    /// pasan a `Skipped`; las operaciones activas sin pendientes pasan a `Cancelled`.
    /// Devuelve las operaciones afectadas.
    fn reset_account(&self, id: AccountId) -> Result<Vec<OperationId>>;

    fn list_senders(&self, query: &SenderQuery) -> Result<SenderPage>;
    fn list_messages(&self, query: &MessageQuery) -> Result<MessagePage>;
    /// Cuántos correos visibles hay en cada uno, en el mismo orden.
    fn count_messages(&self, scopes: &[MailScope]) -> Result<Vec<u32>>;
    fn message(&self, id: MessageId) -> Result<MessageRow>;
    /// Omite los que ya no existen.
    fn set_seen(&self, ids: &[MessageId], seen: bool) -> Result<()>;
    /// Omite los que ya no existen.
    fn set_in_inbox(&self, ids: &[MessageId], in_inbox: bool) -> Result<()>;
    fn body(&self, id: MessageId) -> Result<Option<RenderedMessage>>;
    fn put_body(&self, id: MessageId, body: &RenderedMessage) -> Result<()>;

    /// Correos visibles que cumplen la selección, sin protegidos ni, si toca, destacados.
    fn select_trash_targets(&self, selection: &TrashSelection) -> Result<TrashTargets>;
    fn create_operation(&self, operation: &NewOperation) -> Result<Operation>;
    fn operation(&self, id: OperationId) -> Result<Operation>;
    fn list_operations(&self, states: &[OperationState]) -> Result<Vec<Operation>>;
    /// Cambio atómico. `false` si el estado actual no está en `from`.
    fn transition_operation(
        &self,
        id: OperationId,
        from: &[OperationState],
        to: OperationState,
        error: Option<&str>,
    ) -> Result<bool>;
    fn pending_items(&self, id: OperationId) -> Result<Vec<OperationItem>>;
    /// `Moved` borra además el correo guardado y recuerda su `gmail_id`, también tras
    /// `reset_account`, para que ninguna regla vuelva a tocarlo si el usuario lo rescata.
    fn finish_items(&self, id: OperationId, ids: &[MessageId], state: ItemState) -> Result<()>;
    /// Pasa a `Skipped` los pendientes que ahora están protegidos, o destacados si no se incluían.
    fn skip_ineligible_items(&self, id: OperationId) -> Result<u32>;
    /// `Failed` vuelve a `Pending`.
    fn retry_failed_items(&self, id: OperationId) -> Result<u32>;

    /// Cabeceras del correo más reciente que las tenga, por cuenta y dirección.
    fn unsubscribe_sources(
        &self,
        account_ids: Option<&[AccountId]>,
        group_by: GroupBy,
        keys: &[String],
    ) -> Result<Vec<UnsubscribeSource>>;
    fn record_unsubscribe(&self, result: &UnsubscribeResult, at: i64) -> Result<()>;
    fn set_protected(&self, addresses: &[String], protected: bool) -> Result<()>;
    /// `key`: dirección o dominio. Cada una se fija por separado.
    fn set_pinned(&self, key: &str, pinned: bool) -> Result<()>;

    /// De la más antigua a la más nueva.
    fn list_rules(&self) -> Result<Vec<Rule>>;
    /// Con `id` cambia la que hay y conserva `applied`; `NotFound` si ya no existe.
    fn save_rule(&self, id: Option<RuleId>, draft: &RuleDraft) -> Result<Rule>;
    /// Borrar una que no existe no es un error.
    fn delete_rule(&self, id: RuleId) -> Result<()>;
    /// Correos visibles de la cuenta que ninguna regla ha mirado aún, como los lista
    /// `list_messages`.
    fn rule_queue(&self, id: AccountId) -> Result<Vec<MessageRow>>;
    /// Saca esos correos de la cola y suma a cada regla los que le tocaron, en una transacción.
    /// Omite los correos y las reglas que ya no existen.
    fn finish_rules(&self, ids: &[MessageId], applied: &[(RuleId, u32)]) -> Result<()>;
}
