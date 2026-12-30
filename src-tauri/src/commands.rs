//! Órdenes de `ui/src/lib/tauriBackend.ts`. Sin lógica: solo llaman a `Engine`.

use altrbox_core::*;
use altrbox_engine::Engine;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

type App<'a> = State<'a, Engine>;

/// `false` si no hay llavero y las contraseñas solo duran hasta cerrar.
pub struct PasswordsPersist(pub bool);

#[tauri::command]
pub fn passwords_persist(persist: State<'_, PasswordsPersist>) -> bool {
    persist.0
}

#[tauri::command]
pub async fn add_account(engine: App<'_>, email: String, password: String) -> Result<Account> {
    engine.add_account(&email, Secret::new(password)).await
}

#[tauri::command]
pub async fn reconnect_account(
    engine: App<'_>,
    account_id: AccountId,
    password: String,
) -> Result<()> {
    engine.reconnect_account(account_id, Secret::new(password)).await
}

#[tauri::command]
pub async fn list_accounts(engine: App<'_>) -> Result<Vec<Account>> {
    engine.list_accounts().await
}

#[tauri::command]
pub async fn remove_account(engine: App<'_>, account_id: AccountId) -> Result<()> {
    engine.remove_account(account_id).await
}

#[tauri::command]
pub async fn sync_now(engine: App<'_>) -> Result<()> {
    engine.sync_now().await
}

#[tauri::command]
pub async fn list_senders(engine: App<'_>, query: SenderQuery) -> Result<SenderPage> {
    engine.list_senders(query).await
}

#[tauri::command]
pub async fn list_messages(engine: App<'_>, query: MessageQuery) -> Result<MessagePage> {
    engine.list_messages(query).await
}

#[tauri::command]
pub async fn open_message(engine: App<'_>, message_id: MessageId) -> Result<OpenedMessage> {
    engine.open_message(message_id).await
}

#[tauri::command]
pub async fn load_remote_images(engine: App<'_>, message_id: MessageId) -> Result<String> {
    engine.load_remote_images(message_id).await
}

#[tauri::command]
pub async fn preview_trash(engine: App<'_>, selection: TrashSelection) -> Result<TrashPreview> {
    engine.preview_trash(selection).await
}

#[tauri::command]
pub async fn confirm_trash(
    engine: App<'_>,
    preview_id: String,
    accept_transactional: bool,
) -> Result<Operation> {
    engine.confirm_trash(&preview_id, accept_transactional).await
}

#[tauri::command]
pub async fn list_labels(
    engine: App<'_>,
    account_ids: Option<Vec<AccountId>>,
) -> Result<Vec<String>> {
    engine.list_labels(account_ids).await
}

#[tauri::command]
pub async fn add_label(engine: App<'_>, selection: MessageSelection, label: String) -> Result<u32> {
    engine.add_label(selection, &label).await
}

#[tauri::command]
pub async fn set_seen(engine: App<'_>, selection: MessageSelection, seen: bool) -> Result<u32> {
    engine.set_seen(selection, seen).await
}

#[tauri::command]
pub async fn set_in_inbox(
    engine: App<'_>,
    selection: MessageSelection,
    in_inbox: bool,
) -> Result<Vec<MessageId>> {
    engine.set_in_inbox(selection, in_inbox).await
}

#[tauri::command]
pub async fn count_messages(engine: App<'_>, scopes: Vec<MailScope>) -> Result<Vec<u32>> {
    engine.count_messages(scopes).await
}

#[tauri::command]
pub async fn list_rules(engine: App<'_>) -> Result<Vec<Rule>> {
    engine.list_rules().await
}

#[tauri::command]
pub async fn save_rule(engine: App<'_>, rule_id: Option<RuleId>, draft: RuleDraft) -> Result<Rule> {
    engine.save_rule(rule_id, draft).await
}

#[tauri::command]
pub async fn delete_rule(engine: App<'_>, rule_id: RuleId) -> Result<()> {
    engine.delete_rule(rule_id).await
}

#[tauri::command]
pub async fn preview_rule(engine: App<'_>, draft: RuleDraft) -> Result<RulePreview> {
    engine.preview_rule(draft).await
}

#[tauri::command]
pub async fn apply_rule(engine: App<'_>, rule_id: RuleId) -> Result<u32> {
    engine.apply_rule(rule_id).await
}

#[tauri::command]
pub async fn undo_operation(engine: App<'_>, operation_id: OperationId) -> Result<Operation> {
    engine.undo_operation(operation_id).await
}

#[tauri::command]
pub async fn resume_operation(engine: App<'_>, operation_id: OperationId) -> Result<Operation> {
    engine.resume_operation(operation_id).await
}

#[tauri::command]
pub async fn list_operations(engine: App<'_>) -> Result<Vec<Operation>> {
    engine.list_operations().await
}

#[tauri::command]
pub async fn preview_unsubscribe(
    engine: App<'_>,
    account_ids: Option<Vec<AccountId>>,
    group_by: GroupBy,
    keys: Vec<String>,
) -> Result<UnsubscribePreview> {
    engine.preview_unsubscribe(account_ids, group_by, keys).await
}

#[tauri::command]
pub async fn confirm_unsubscribe(
    engine: App<'_>,
    preview_id: String,
) -> Result<Vec<UnsubscribeResult>> {
    engine.confirm_unsubscribe(&preview_id).await
}

#[tauri::command]
pub async fn set_sender_protected(
    engine: App<'_>,
    addresses: Vec<String>,
    is_protected: bool,
) -> Result<()> {
    engine.set_sender_protected(addresses, is_protected).await
}

#[tauri::command]
pub async fn set_sender_pinned(engine: App<'_>, key: String, is_pinned: bool) -> Result<()> {
    engine.set_sender_pinned(key, is_pinned).await
}

#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> Result<()> {
    let url = external_url(&url)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|_| AltrboxError::new(ErrorCode::Internal, "no se pudo abrir el enlace"))
}

/// Un enlace de un correo solo puede abrir el navegador o el programa de correo.
fn external_url(raw: &str) -> Result<String> {
    match url::Url::parse(raw) {
        Ok(url) if matches!(url.scheme(), "http" | "https" | "mailto") => Ok(url.into()),
        _ => Err(AltrboxError::new(ErrorCode::BlockedUrl, "esquema no permitido")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_opens_web_and_mail_links() {
        for ok in ["https://a.example/x", "HTTP://a.example", "mailto:a@b.example"] {
            assert!(external_url(ok).is_ok(), "{ok}");
        }
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "smb://x/y", "/tmp/a", ""] {
            assert_eq!(external_url(bad).unwrap_err().code, ErrorCode::BlockedUrl, "{bad}");
        }
    }
}
