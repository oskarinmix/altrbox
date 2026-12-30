#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use altrbox_core::Clock;
use altrbox_engine::{Deps, Engine, EngineConfig};
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tokio::sync::broadcast::error::RecvError;

/// Altrbox was called Grust: its data folder had this name.
const OLD_IDENTIFIER: &str = "app.grust.desktop";

struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
    }
}

async fn start_engine(app: &AppHandle) -> Result<Engine, Box<dyn std::error::Error>> {
    let folder = app.path().app_data_dir()?;
    std::fs::create_dir_all(&folder)?;
    let database = folder.join("altrbox.db");
    altrbox_store::adopt_database(
        &folder.with_file_name(OLD_IDENTIFIER).join("grust.db"),
        &database,
    )?;
    let secrets = altrbox_secrets::Keychain::new();
    app.manage(commands::PasswordsPersist(secrets.is_persistent()));
    let deps = Deps {
        store: Arc::new(altrbox_store::SqliteStore::open(&database)?),
        mail: Arc::new(altrbox_mail::GmailConnector::new()),
        secrets: Arc::new(secrets),
        renderer: Arc::new(altrbox_content::HtmlRenderer::new()),
        web: Arc::new(altrbox_unsub::WebClient::new()?),
        clock: Arc::new(SystemClock),
    };
    Ok(Engine::start(deps, EngineConfig::default()).await?)
}

fn forward_events(app: AppHandle, engine: &Engine) {
    let mut events = engine.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => drop(app.emit("engine", event)),
                // Se perdieron eventos: que la interfaz vuelva a pedir las listas.
                Err(RecvError::Lagged(_)) => {
                    drop(app.emit("engine", altrbox_core::EngineEvent::SendersChanged));
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let engine = tauri::async_runtime::block_on(start_engine(app.handle()))?;
            forward_events(app.handle().clone(), &engine);
            app.manage(engine);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::add_account,
            commands::reconnect_account,
            commands::list_accounts,
            commands::remove_account,
            commands::passwords_persist,
            commands::sync_now,
            commands::list_senders,
            commands::list_messages,
            commands::open_message,
            commands::load_remote_images,
            commands::preview_trash,
            commands::confirm_trash,
            commands::list_labels,
            commands::add_label,
            commands::set_seen,
            commands::set_in_inbox,
            commands::count_messages,
            commands::list_rules,
            commands::save_rule,
            commands::delete_rule,
            commands::preview_rule,
            commands::apply_rule,
            commands::undo_operation,
            commands::resume_operation,
            commands::list_operations,
            commands::preview_unsubscribe,
            commands::confirm_unsubscribe,
            commands::set_sender_protected,
            commands::set_sender_pinned,
            commands::open_external,
        ])
        .build(tauri::generate_context!())
        .expect("no se pudo iniciar Altrbox")
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(engine) = app.try_state::<Engine>()
            {
                // Una red lenta no debe retener el cierre: el avance ya está guardado.
                tauri::async_runtime::block_on(async {
                    let _ = tokio::time::timeout(Duration::from_secs(3), engine.shutdown()).await;
                });
            }
        });
}
