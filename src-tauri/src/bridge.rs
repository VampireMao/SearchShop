use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request, Response,
};
use tokio_tungstenite::tungstenite::http::{Response as HttpResponse, StatusCode};
use tokio_tungstenite::tungstenite::Message;

use crate::models::BrowserInfo;

pub const BRIDGE_PORT: u16 = 17890;
pub const BRIDGE_TOKEN: &str = "searchshop-local";

#[derive(Clone)]
pub struct ExtensionBridge {
    inner: Arc<BridgeInner>,
}

struct BridgeInner {
    connected: AtomicBool,
    info: Mutex<Option<BrowserInfo>>,
    sender: Mutex<Option<mpsc::Sender<Value>>>,
    pending: Mutex<HashMap<String, oneshot::Sender<BridgeResult>>>,
    next_id: AtomicU64,
    next_conn: AtomicU64,
    active_conn: Mutex<Option<u64>>,
}

struct BridgeResult {
    ok: bool,
    data: Value,
    error: Option<String>,
}

impl ExtensionBridge {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(BridgeInner {
                connected: AtomicBool::new(false),
                info: Mutex::new(None),
                sender: Mutex::new(None),
                pending: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(1),
                next_conn: AtomicU64::new(1),
                active_conn: Mutex::new(None),
            }),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.inner.connected.load(Ordering::Relaxed)
    }

    pub fn info(&self) -> Option<BrowserInfo> {
        self.inner.info.lock().ok().and_then(|info| info.clone())
    }

    pub async fn call(&self, action: &str, payload: Value, timeout: Duration) -> Result<Value> {
        if !self.is_connected() {
            return Err(anyhow!("浏览器扩展未连接"));
        }

        let id = format!("{}", self.inner.next_id.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        self.inner
            .pending
            .lock()
            .unwrap()
            .insert(id.clone(), tx);

        let message = json!({ "id": id, "action": action, "payload": payload });
        let sender = self.inner.sender.lock().unwrap().clone();
        let Some(sender) = sender else {
            self.inner.pending.lock().unwrap().remove(&id);
            return Err(anyhow!("浏览器扩展未连接"));
        };

        if sender.send(message).await.is_err() {
            self.inner.pending.lock().unwrap().remove(&id);
            return Err(anyhow!("浏览器扩展连接已断开"));
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => {
                if result.ok {
                    Ok(result.data)
                } else {
                    Err(anyhow!(
                        result
                            .error
                            .unwrap_or_else(|| "扩展执行失败".to_string())
                    ))
                }
            }
            Ok(Err(_)) => Err(anyhow!("浏览器扩展连接已断开")),
            Err(_) => {
                self.inner.pending.lock().unwrap().remove(&id);
                Err(anyhow!("浏览器扩展响应超时"))
            }
        }
    }

    fn set_connected(&self, info: BrowserInfo, sender: mpsc::Sender<Value>) -> u64 {
        let conn_id = self.inner.next_conn.fetch_add(1, Ordering::Relaxed);
        self.inner.connected.store(true, Ordering::Relaxed);
        *self.inner.info.lock().unwrap() = Some(info);
        *self.inner.sender.lock().unwrap() = Some(sender);
        *self.inner.active_conn.lock().unwrap() = Some(conn_id);
        conn_id
    }

    fn set_disconnected(&self, conn_id: u64) -> Option<BrowserInfo> {
        let active = *self.inner.active_conn.lock().unwrap();
        if active != Some(conn_id) {
            return None;
        }

        self.inner.connected.store(false, Ordering::Relaxed);
        *self.inner.sender.lock().unwrap() = None;
        *self.inner.active_conn.lock().unwrap() = None;

        let pending = std::mem::take(&mut *self.inner.pending.lock().unwrap());
        for (_, tx) in pending {
            let _ = tx.send(BridgeResult {
                ok: false,
                data: Value::Null,
                error: Some("浏览器扩展已断开".to_string()),
            });
        }

        self.inner.info.lock().ok().and_then(|mut info| info.take())
    }

    fn handle_response(&self, message: Value) {
        let Some(id) = message.get("id").and_then(|value| value.as_str()) else {
            return;
        };
        let result = BridgeResult {
            ok: message
                .get("ok")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            data: message.get("data").cloned().unwrap_or(Value::Null),
            error: message
                .get("error")
                .and_then(|value| value.as_str())
                .map(|value| value.to_string()),
        };

        if let Some(tx) = self.inner.pending.lock().unwrap().remove(id) {
            let _ = tx.send(result);
        }
    }
}

pub async fn run_server(bridge: ExtensionBridge, app: AppHandle) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", BRIDGE_PORT)).await?;

    loop {
        let (stream, _) = listener.accept().await?;
        let bridge = bridge.clone();
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(error) = handle_connection(stream, bridge, app).await {
                eprintln!("extension bridge error: {error}");
            }
        });
    }
}

async fn handle_connection(
    stream: TcpStream,
    bridge: ExtensionBridge,
    app: AppHandle,
) -> Result<()> {
    let mut ws = tokio_tungstenite::accept_hdr_async(
        stream,
        |request: &Request, response: Response| {
            let origin = request
                .headers()
                .get("origin")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("");
            let allowed = origin.is_empty()
                || origin.starts_with("chrome-extension://")
                || origin.starts_with("extension://");

            if allowed {
                Ok(response)
            } else {
                let error: ErrorResponse = HttpResponse::builder()
                    .status(StatusCode::FORBIDDEN)
                    .body(Some("invalid origin".to_string()))
                    .expect("valid error response");
                Err(error)
            }
        },
    )
    .await?;

    let hello = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .map_err(|_| anyhow!("等待扩展握手超时"))?
        .ok_or_else(|| anyhow!("扩展连接关闭"))??;

    let Message::Text(hello_text) = hello else {
        return Err(anyhow!("扩展握手必须是文本消息"));
    };

    let hello: Value = serde_json::from_str(hello_text.as_str())?;
    if hello.get("type").and_then(|value| value.as_str()) != Some("hello") {
        return Err(anyhow!("扩展握手格式错误"));
    }
    if hello.get("token").and_then(|value| value.as_str()) != Some(BRIDGE_TOKEN) {
        return Err(anyhow!("扩展握手 token 错误"));
    }

    let browser = hello
        .get("browser")
        .and_then(|value| value.as_str())
        .unwrap_or("浏览器");
    let version = hello
        .get("version")
        .and_then(|value| value.as_str())
        .unwrap_or("unknown");

    let info = BrowserInfo {
        kind: format!("{browser} 扩展"),
        path: String::new(),
        connected: true,
        message: format!("扩展 v{version} 已连接到你的日常浏览器"),
    };

    let (out_tx, mut out_rx) = mpsc::channel::<Value>(64);
    let conn_id = bridge.set_connected(info.clone(), out_tx);
    let _ = app.emit("browser://status", info);

    let (mut sink, mut read_stream) = ws.split();
    let writer = tokio::spawn(async move {
        while let Some(message) = out_rx.recv().await {
            let payload = message.to_string();
            if sink
                .send(Message::Text(payload.into()))
                .await
                .is_err()
            {
                break;
            }
        }
    });

    while let Some(message) = read_stream.next().await {
        let message = match message {
            Ok(Message::Text(text)) => text.to_string(),
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(_) => break,
        };

        let value: Value = match serde_json::from_str(&message) {
            Ok(value) => value,
            Err(_) => continue,
        };

        if value.get("id").is_some() {
            bridge.handle_response(value);
        }
    }

    writer.abort();

    if let Some(mut info) = bridge.set_disconnected(conn_id) {
        info.connected = false;
        info.message = "扩展已断开，请重新打开浏览器或点击扩展图标".to_string();
        let _ = app.emit("browser://status", info);
    }

    Ok(())
}
