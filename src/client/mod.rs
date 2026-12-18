pub mod protocol;

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::Local;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use uuid::Uuid;

use protocol::{
    AgentListResult, ClientMessage, ServerMessage, TimelinePage, WorkspaceListResult, hello_json,
};

pub type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Clone, Default)]
pub struct Logger {
    path: Option<Arc<PathBuf>>,
    file: Arc<Mutex<Option<File>>>,
}

impl Logger {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path: path.map(Arc::new),
            file: Arc::new(Mutex::new(None)),
        }
    }

    pub fn log(&self, message: &str) {
        let Some(path) = &self.path else {
            return;
        };
        let Ok(mut slot) = self.file.lock() else {
            return;
        };
        if slot.is_none() {
            match OpenOptions::new()
                .create(true)
                .append(true)
                .open(path.as_ref())
            {
                Ok(file) => *slot = Some(file),
                Err(_) => return,
            }
        }
        if let Some(file) = slot.as_mut() {
            let stamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
            let _ = writeln!(file, "[{stamp}] {message}");
            let _ = file.flush();
        }
    }
}

#[derive(Debug, Clone)]
pub enum ClientCommand {
    Request { method: String, params: Value },
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ClientEvent {
    Connecting {
        url: String,
        attempt: u32,
    },
    Connected {
        url: String,
        server_info: Value,
        connection_id: String,
        negotiated_capabilities: Vec<String>,
    },
    Disconnected {
        reason: String,
    },
    RpcResult {
        method: String,
        request_id: String,
        result: Value,
    },
    RpcError {
        method: String,
        request_id: Option<String>,
        code: String,
        message: String,
    },
    Event {
        method: String,
        params: Value,
    },
}

#[derive(Clone)]
pub struct ClientHandle {
    tx: mpsc::Sender<ClientCommand>,
}

impl ClientHandle {
    pub async fn send(&self, command: ClientCommand) -> Result<()> {
        self.tx
            .send(command)
            .await
            .map_err(|_| anyhow!("client task stopped"))
    }
}

pub fn spawn(
    url: String,
    token: Option<String>,
    logger: Logger,
) -> (
    ClientHandle,
    mpsc::Receiver<ClientEvent>,
    tokio::task::JoinHandle<()>,
) {
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<ClientCommand>(128);
    let (ev_tx, ev_rx) = mpsc::channel::<ClientEvent>(512);
    let handle = ClientHandle { tx: cmd_tx };
    let task = tokio::spawn(async move {
        let mut attempt: u32 = 0;
        loop {
            let _ = ev_tx
                .send(ClientEvent::Connecting {
                    url: url.clone(),
                    attempt,
                })
                .await;
            logger.log(&format!("connecting to {url} (attempt {attempt})"));
            match connect_and_handshake(&url, token.as_deref(), &logger).await {
                Ok((ws, handshake)) => {
                    attempt = 0;
                    logger.log(&format!(
                        "connected {} connection_id={}",
                        url, handshake.connection_id
                    ));
                    if ev_tx
                        .send(ClientEvent::Connected {
                            url: url.clone(),
                            server_info: handshake.info.clone(),
                            connection_id: handshake.connection_id.clone(),
                            negotiated_capabilities: handshake.negotiated_capabilities.clone(),
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                    let reason = run_session(ws, &mut cmd_rx, &ev_tx, &logger).await;
                    logger.log(&format!("disconnected: {reason}"));
                    let _ = ev_tx.send(ClientEvent::Disconnected { reason }).await;
                }
                Err(error) => {
                    let reason = format!("{error:#}");
                    logger.log(&format!("connect failed: {reason}"));
                    let _ = ev_tx.send(ClientEvent::Disconnected { reason }).await;
                }
            }
            attempt = attempt.saturating_add(1);
            let delay = Duration::from_millis(match attempt {
                0 | 1 => 800,
                2 => 1500,
                3 => 3000,
                4 => 5000,
                _ => 10_000,
            });
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                maybe = cmd_rx.recv() => {
                    if maybe.is_none() {
                        break;
                    }
                    // Commands issued while disconnected are dropped; the UI re-bootstraps on Connected.
                }
            }
        }
    });
    (handle, ev_rx, task)
}

pub struct Handshake {
    pub info: Value,
    pub connection_id: String,
    pub negotiated_capabilities: Vec<String>,
}

pub async fn connect_and_handshake(
    url: &str,
    token: Option<&str>,
    logger: &Logger,
) -> Result<(WsStream, Handshake)> {
    let mut request = url
        .into_client_request()
        .with_context(|| format!("invalid WebSocket URL: {url}"))?;
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        let header = HeaderValue::from_str(&format!("Bearer {token}"))
            .context("token contains invalid header characters")?;
        request.headers_mut().insert("Authorization", header);
    }
    let (mut ws, _response) = connect_async(request)
        .await
        .with_context(|| format!("connect WebSocket {url}"))?;

    let hello = hello_json("ait-tui");
    let hello_text = serde_json::to_string(&hello)?;
    logger.log(&format!("send hello ({} bytes)", hello_text.len()));
    ws.send(Message::Text(hello_text.into()))
        .await
        .context("send hello")?;

    let deadline = Duration::from_secs(12);
    let handshake = tokio::time::timeout(deadline, async {
        loop {
            let Some(frame) = ws.next().await else {
                bail!("connection closed during handshake");
            };
            let frame = frame.context("read handshake frame")?;
            let Message::Text(text) = frame else {
                continue;
            };
            let value: Value = serde_json::from_str(&text).context("parse handshake JSON")?;
            match ServerMessage::from_value(value) {
                ServerMessage::ServerInfo {
                    info,
                    connection_id,
                    negotiated_capabilities,
                } => {
                    return Ok(Handshake {
                        info,
                        connection_id,
                        negotiated_capabilities,
                    });
                }
                ServerMessage::Error { code, message, .. } => {
                    bail!("handshake rejected: {code}: {message}");
                }
                _ => {}
            }
        }
    })
    .await
    .map_err(|_| anyhow!("timed out waiting for server_info"))??;
    Ok((ws, handshake))
}

async fn run_session(
    ws: WsStream,
    cmd_rx: &mut mpsc::Receiver<ClientCommand>,
    ev_tx: &mpsc::Sender<ClientEvent>,
    logger: &Logger,
) -> String {
    let (mut sink, mut stream) = ws.split();
    let mut pending: HashMap<String, String> = HashMap::new();
    loop {
        tokio::select! {
            maybe = stream.next() => {
                match maybe {
                    Some(Ok(Message::Text(text))) => {
                        let raw = text.to_string();
                        logger.log(&format!("<- {}", truncate_for_log(&raw, 4000)));
                        let message = match ServerMessage::from_slice(raw.as_bytes()) {
                            Ok(message) => message,
                            Err(error) => {
                                logger.log(&format!("invalid server JSON: {error}"));
                                continue;
                            }
                        };
                        match message {
                            ServerMessage::Response { request_id, result } => {
                                let method = pending.remove(&request_id).unwrap_or_default();
                                if ev_tx.send(ClientEvent::RpcResult { method, request_id, result }).await.is_err() {
                                    return "ui channel closed".to_owned();
                                }
                            }
                            ServerMessage::Error { request_id, code, message, .. } => {
                                let method = request_id
                                    .as_deref()
                                    .and_then(|id| pending.remove(id))
                                    .unwrap_or_default();
                                if ev_tx.send(ClientEvent::RpcError { method, request_id, code, message }).await.is_err() {
                                    return "ui channel closed".to_owned();
                                }
                            }
                            ServerMessage::Event { method, params } => {
                                if ev_tx.send(ClientEvent::Event { method, params }).await.is_err() {
                                    return "ui channel closed".to_owned();
                                }
                            }
                            ServerMessage::Status { .. } | ServerMessage::ServerInfo { .. } => {}
                            ServerMessage::Unknown(value) => {
                                logger.log(&format!("unknown server message: {}", truncate_for_log(&value.to_string(), 500)));
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if let Err(error) = sink.send(Message::Pong(payload)).await {
                            return format!("send pong failed: {error}");
                        }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        return format!("server closed connection: {frame:?}");
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return format!("read error: {error}"),
                    None => return "stream ended".to_owned(),
                }
            }
            maybe = cmd_rx.recv() => {
                match maybe {
                    Some(ClientCommand::Request { method, params }) => {
                        let request_id = Uuid::new_v4().to_string();
                        let message = ClientMessage::request(&request_id, &method, params);
                        let text = match serde_json::to_string(&message) {
                            Ok(text) => text,
                            Err(error) => {
                                logger.log(&format!("encode request failed: {error}"));
                                continue;
                            }
                        };
                        logger.log(&format!("-> {}", truncate_for_log(&text, 4000)));
                        if let Err(error) = sink.send(Message::Text(text.into())).await {
                            return format!("send error: {error}");
                        }
                        pending.insert(request_id, method);
                    }
                    None => return "command channel closed".to_owned(),
                }
            }
        }
    }
}

fn truncate_for_log(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) && end > 0 {
        end -= 1;
    }
    format!("{}…({} bytes)", &text[..end], text.len())
}

async fn rpc_on_stream(
    ws: &mut WsStream,
    request_id: &str,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value> {
    let message = ClientMessage::request(request_id, method, params);
    ws.send(Message::Text(serde_json::to_string(&message)?.into()))
        .await
        .with_context(|| format!("send {method}"))?;
    tokio::time::timeout(timeout, async {
        loop {
            let Some(frame) = ws.next().await else {
                bail!("connection closed while waiting for {method}");
            };
            let frame = frame.context("read probe frame")?;
            let Message::Text(text) = frame else {
                continue;
            };
            let value: Value = serde_json::from_str(&text).context("parse probe response")?;
            match ServerMessage::from_value(value) {
                ServerMessage::Response {
                    request_id: id,
                    result,
                } if id == request_id => return Ok(result),
                ServerMessage::Error {
                    request_id: id,
                    code,
                    message,
                    ..
                } if id.as_deref() == Some(request_id) || id.is_none() => {
                    bail!("{method} failed: {code}: {message}");
                }
                _ => {}
            }
        }
    })
    .await
    .map_err(|_| anyhow!("timed out waiting for {method}"))?
}

pub async fn probe(url: &str, token: Option<&str>, logger: &Logger) -> Result<String> {
    let (mut ws, handshake) = connect_and_handshake(url, token, logger).await?;
    let mut out = String::new();
    let version = handshake
        .info
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    out.push_str("Ait daemon probe OK\n");
    out.push_str(&format!("URL: {url}\n"));
    out.push_str(&format!(
        "Server: version={version} connection_id={} negotiated_capabilities={}\n",
        handshake.connection_id,
        handshake.negotiated_capabilities.len()
    ));

    let workspaces_result = rpc_on_stream(
        &mut ws,
        "probe-workspaces",
        "workspace.list.request",
        json!({}),
        Duration::from_secs(20),
    )
    .await?;
    let workspaces = WorkspaceListResult::from_value(&workspaces_result);
    out.push_str(&format!("Workspaces: {}\n", workspaces.entries.len()));
    for workspace in workspaces.entries.iter().take(8) {
        out.push_str(&format!(
            "  - {} [{}] ({}) {}\n",
            workspace.display_name(),
            workspace.id,
            workspace.workspace_directory,
            workspace_status_suffix(workspace)
        ));
    }

    let agents_result = rpc_on_stream(
        &mut ws,
        "probe-agents",
        "agent.list.request",
        json!({"scope": "active"}),
        Duration::from_secs(20),
    )
    .await?;
    let agents = AgentListResult::from_value(&agents_result);
    out.push_str(&format!("Agents: {}\n", agents.entries.len()));
    for agent in agents.entries.iter().take(8) {
        out.push_str(&format!(
            "  - {} [{} · {}] id={} workspace={} pending={}\n",
            agent.display_title(),
            agent.provider,
            agent.status,
            agent.id,
            agent.workspace_id.as_deref().unwrap_or("-"),
            agent.pending_permissions.len()
        ));
    }

    if let Some(agent) = agents.entries.first() {
        let timeline_result = rpc_on_stream(
            &mut ws,
            "probe-timeline",
            "agent.timeline.get.request",
            json!({
                "agentId": agent.id,
                "direction": "tail",
                "limit": 50,
            }),
            Duration::from_secs(30),
        )
        .await?;
        let page = TimelinePage::from_value(&timeline_result);
        out.push_str(&format!(
            "Timeline for {} ({}): {} entries, epoch={}, hasOlder={}\n",
            agent.display_title(),
            agent.id,
            page.entries.len(),
            page.epoch,
            page.has_older
        ));
        for entry in page
            .entries
            .iter()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            out.push_str(&format!(
                "  - [{}..{}] {}: {}\n",
                entry.seq_start,
                entry.seq_end,
                entry.item_type(),
                preview_item(&entry.item)
            ));
        }
    } else {
        out.push_str("Timeline: skipped (no active agents)\n");
    }
    let _ = ws.close(None).await;
    Ok(out)
}

fn workspace_status_suffix(workspace: &protocol::Workspace) -> String {
    if workspace.labels.is_empty() {
        String::new()
    } else {
        format!("labels={}", workspace.labels.join(","))
    }
}

fn preview_item(item: &Value) -> String {
    let text = item
        .get("text")
        .and_then(Value::as_str)
        .or_else(|| item.get("message").and_then(Value::as_str))
        .or_else(|| item.get("name").and_then(Value::as_str))
        .or_else(|| {
            item.get("detail")
                .and_then(|detail| detail.get("command").or_else(|| detail.get("filePath")))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: String = flat.chars().take(90).collect();
    if chars.is_empty() {
        "(no text)".to_owned()
    } else if chars.len() < flat.len() {
        format!("{chars}…")
    } else {
        chars
    }
}
