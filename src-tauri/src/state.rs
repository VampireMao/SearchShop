use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use sqlx::SqlitePool;
use tokio::sync::mpsc;

use crate::agent::AgentCommand;
use crate::bridge::ExtensionBridge;

pub struct AppState {
    pub db: SqlitePool,
    pub tx: mpsc::Sender<AgentCommand>,
    pub cancelled: Arc<Mutex<HashSet<String>>>,
    pub resume: Arc<Mutex<HashSet<String>>>,
    pub bridge: ExtensionBridge,
}
