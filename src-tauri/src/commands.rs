use std::time::Duration;

use serde_json::json;
use tauri::path::BaseDirectory;
use tauri::{Manager, State};
use uuid::Uuid;

use crate::agent::AgentCommand;
use crate::db;
use crate::llm::{self, LlmSettings, LlmSettingsInput, LlmTestResult};
use crate::markdown;
use crate::models::{AppInfo, BrowserInfo, SearchSpec, TaskDetail, TaskRow};
use crate::state::AppState;

#[tauri::command]
pub async fn list_tasks(state: State<'_, AppState>) -> Result<Vec<TaskRow>, String> {
    db::list_tasks(&state.db).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_task(task_id: String, state: State<'_, AppState>) -> Result<TaskDetail, String> {
    let task = db::get_task(&state.db, &task_id)
        .await
        .map_err(|e| e.to_string())?;
    let steps = db::list_steps(&state.db, &task_id)
        .await
        .map_err(|e| e.to_string())?;
    let products = db::list_products(&state.db, &task_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(TaskDetail {
        task,
        steps,
        products,
    })
}

#[tauri::command]
pub async fn create_task(
    spec: SearchSpec,
    state: State<'_, AppState>,
) -> Result<TaskRow, String> {
    let keywords = spec.keywords.trim().to_string();
    if keywords.is_empty() {
        return Err("搜索关键词不能为空".into());
    }

    let mut spec = spec;
    spec.max_pages = spec.max_pages.clamp(1, 10);
    spec.top_n = spec.top_n.clamp(1, 50);

    let id = Uuid::new_v4().to_string();
    let task = db::insert_task(&state.db, &id, &spec, &keywords, spec.max_pages)
        .await
        .map_err(|e| e.to_string())?;

    state
        .tx
        .send(AgentCommand::Start { task_id: id })
        .await
        .map_err(|e| e.to_string())?;

    Ok(task)
}

#[tauri::command]
pub async fn cancel_task(task_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state
        .cancelled
        .lock()
        .map_err(|e| e.to_string())?
        .insert(task_id.clone());

    db::set_task_status(&state.db, &task_id, "cancelled", None)
        .await
        .map_err(|e| e.to_string())?;

    let _ = state.tx.send(AgentCommand::Cancel { task_id }).await;
    Ok(())
}

#[tauri::command]
pub async fn export_markdown(
    task_id: String,
    path: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let task = db::get_task(&state.db, &task_id)
        .await
        .map_err(|e| e.to_string())?;
    let products = db::list_products(&state.db, &task_id)
        .await
        .map_err(|e| e.to_string())?;
    let content = markdown::render(&task, &products);

    if let Some(path) = path {
        if !path.trim().is_empty() {
            tokio::fs::write(&path, &content)
                .await
                .map_err(|e| e.to_string())?;
        }
    }

    Ok(content)
}

#[tauri::command]
pub async fn connect_browser(state: State<'_, AppState>) -> Result<(), String> {
    state
        .tx
        .send(AgentCommand::Connect)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn focus_browser(state: State<'_, AppState>) -> Result<(), String> {
    state
        .bridge
        .call("focus", json!({}), Duration::from_secs(10))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn extension_dir(app: tauri::AppHandle) -> Result<String, String> {
    let mut candidates = Vec::new();

    if let Ok(path) = app.path().resolve("extension", BaseDirectory::Resource) {
        candidates.push(path);
    }
    if let Ok(resource) = app.path().resource_dir() {
        candidates.push(resource.join("extension"));
        candidates.push(resource.join("_up_").join("extension"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("extension"));
            candidates.push(dir.join("_up_").join("extension"));
            candidates.push(dir.join("resources").join("extension"));
            candidates.push(dir.join("resources").join("_up_").join("extension"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("extension"));
        candidates.push(cwd.join("_up_").join("extension"));
        candidates.push(cwd.join("../extension"));
    }

    for path in candidates {
        if path.exists() {
            return Ok(path.display().to_string());
        }
    }

    Err("未找到 extension 目录".into())
}

#[tauri::command]
pub fn open_extension_folder(path: String) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume_task(task_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state
        .resume
        .lock()
        .map_err(|e| e.to_string())?
        .insert(task_id);
    Ok(())
}

#[tauri::command]
pub fn browser_status(state: State<'_, AppState>) -> Option<BrowserInfo> {
    state.bridge.info()
}

#[tauri::command]
pub async fn get_llm_settings(state: State<'_, AppState>) -> Result<LlmSettings, String> {
    llm::load_settings(&state.db)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_llm_settings(
    input: LlmSettingsInput,
    state: State<'_, AppState>,
) -> Result<LlmSettings, String> {
    llm::save_settings(&state.db, input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn test_llm_connection(
    input: LlmSettingsInput,
    state: State<'_, AppState>,
) -> Result<LlmTestResult, String> {
    llm::test_connection(&state.db, input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        demo_mode: false,
    }
}
