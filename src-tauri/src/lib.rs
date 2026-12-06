mod agent;
mod bridge;
mod commands;
mod db;
mod llm;
mod markdown;
mod models;
mod ranking;
mod state;
mod taobao;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use tauri::Manager;
use tokio::sync::mpsc;

use bridge::ExtensionBridge;
use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let app_handle = app.handle().clone();
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            std::fs::create_dir_all(&data_dir)?;
            std::fs::create_dir_all(data_dir.join("profiles"))?;
            std::fs::create_dir_all(data_dir.join("tasks"))?;

            let db_path = data_dir.join("searchshop.db");
            let pool = tauri::async_runtime::block_on(db::init(&db_path))
                .map_err(|error| std::io::Error::other(error.to_string()))?;

            let (tx, rx) = mpsc::channel::<agent::AgentCommand>(32);
            let cancelled = Arc::new(Mutex::new(HashSet::new()));
            let resume = Arc::new(Mutex::new(HashSet::new()));
            let bridge = ExtensionBridge::new();

            app.manage(AppState {
                db: pool.clone(),
                tx,
                cancelled: cancelled.clone(),
                resume: resume.clone(),
                bridge: bridge.clone(),
            });

            let server_bridge = bridge.clone();
            let server_app = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = bridge::run_server(server_bridge, server_app).await {
                    eprintln!("extension bridge server failed: {error}");
                }
            });

            let ctx = agent::AgentContext {
                app: app_handle,
                db: pool,
                cancelled,
                resume,
                bridge,
            };

            tauri::async_runtime::spawn(agent::run_agent(ctx, rx));

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_tasks,
            commands::get_task,
            commands::create_task,
            commands::cancel_task,
            commands::export_markdown,
            commands::connect_browser,
            commands::focus_browser,
            commands::check_product_price,
            commands::resume_task,
            commands::browser_status,
            commands::extension_dir,
            commands::open_extension_folder,
            commands::get_preferences,
            commands::save_preferences,
            commands::get_llm_settings,
            commands::save_llm_settings,
            commands::test_llm_connection,
            commands::app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
