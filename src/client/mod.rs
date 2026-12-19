pub mod protocol;

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::Local;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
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
    /// Upload one local file: the `file.upload.request` text request is sent
    /// with `request_id`, then the file streams as binary transfer frames.
    Upload {
        request_id: String,
        params: Value,
        path: PathBuf,
    },
}

/// Host id of the directly connected local daemon.
pub const LOCAL_HOST_ID: &str = "local";

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ClientEvent {
    Connecting {
        host_id: String,
        url: String,
        attempt: u32,
    },
    Connected {
        host_id: String,
        url: String,
        server_info: Value,
        connection_id: String,
        negotiated_capabilities: Vec<String>,
    },
    Disconnected {
        host_id: String,
        reason: String,
    },
    RpcResult {
        host_id: String,
        method: String,
        request_id: String,
        result: Value,
    },
    RpcError {
        host_id: String,
        method: String,
        request_id: Option<String>,
        code: String,
        message: String,
    },
    Event {
        host_id: String,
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

/// Spawn the local-daemon client task feeding events into a shared channel
/// (remote host tasks feed the same channel, tagged by host id).
pub fn spawn_into(
    url: String,
    token: Option<String>,
    logger: Logger,
    ev_tx: mpsc::Sender<ClientEvent>,
) -> (ClientHandle, tokio::task::JoinHandle<()>) {
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<ClientCommand>(128);
    let handle = ClientHandle { tx: cmd_tx };
    let task = tokio::spawn(async move {
        let mut attempt: u32 = 0;
        loop {
            let _ = ev_tx
                .send(ClientEvent::Connecting {
                    host_id: LOCAL_HOST_ID.to_owned(),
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
                            host_id: LOCAL_HOST_ID.to_owned(),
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
                    let reason =
                        run_session(ws, LOCAL_HOST_ID, &mut cmd_rx, &ev_tx, &logger).await;
                    logger.log(&format!("disconnected: {reason}"));
                    let _ = ev_tx
                        .send(ClientEvent::Disconnected {
                            host_id: LOCAL_HOST_ID.to_owned(),
                            reason,
                        })
                        .await;
                }
                Err(error) => {
                    let reason = format!("{error:#}");
                    logger.log(&format!("connect failed: {reason}"));
                    let _ = ev_tx
                        .send(ClientEvent::Disconnected {
                            host_id: LOCAL_HOST_ID.to_owned(),
                            reason,
                        })
                        .await;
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
    (handle, task)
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
    host_id: &str,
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
                        if !forward_server_message(message, host_id, &mut pending, ev_tx, logger)
                            .await
                        {
                            return "ui channel closed".to_owned();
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
                    Some(ClientCommand::Upload {
                        request_id,
                        params,
                        path,
                    }) => {
                        pending.insert(request_id.clone(), "file.upload.request".to_owned());
                        if let Err(error) =
                            upload_file(&mut sink, &request_id, &params, &path).await
                        {
                            pending.remove(&request_id);
                            logger.log(&format!("upload {request_id} failed: {error}"));
                            let _ = ev_tx
                                .send(ClientEvent::RpcError {
                                    host_id: host_id.to_owned(),
                                    method: "file.upload.request".to_owned(),
                                    request_id: Some(request_id),
                                    code: "upload_failed".to_owned(),
                                    message: format!("{error}"),
                                })
                                .await;
                        }
                    }
                    None => return "command channel closed".to_owned(),
                }
            }
        }
    }
}

const FILE_FRAME_BEGIN: u8 = 0x10;
const FILE_FRAME_CHUNK: u8 = 0x11;
const FILE_FRAME_END: u8 = 0x12;
const FILE_UPLOAD_CHUNK_BYTES: usize = 128 * 1024;

/// Encode a file-transfer frame: opcode, request-id length + bytes, payload.
/// `Begin` frames carry a big-endian u16 metadata length before the JSON body.
fn encode_file_frame(opcode: u8, request_id: &str, payload: &[u8]) -> Result<Vec<u8>> {
    let id_len = u8::try_from(request_id.len()).context("upload request id too long")?;
    if id_len == 0 {
        bail!("upload request id is empty");
    }
    let mut frame = Vec::with_capacity(2 + request_id.len() + payload.len());
    frame.push(opcode);
    frame.push(id_len);
    frame.extend_from_slice(request_id.as_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

fn encode_file_begin(request_id: &str, metadata: &Value) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(metadata)?;
    let len = u16::try_from(json.len()).context("upload metadata too long")?;
    let mut payload = Vec::with_capacity(2 + json.len());
    payload.extend_from_slice(&len.to_be_bytes());
    payload.extend_from_slice(&json);
    encode_file_frame(FILE_FRAME_BEGIN, request_id, &payload)
}

/// Send the `file.upload.request` text frame, then stream the file as
/// Begin/Chunk/End binary frames. Runs synchronously inside the session
/// loop, so uploads serialize with other traffic (as in the web client).
async fn upload_file(
    sink: &mut SplitSink<WsStream, Message>,
    request_id: &str,
    params: &Value,
    path: &Path,
) -> Result<()> {
    let text = serde_json::to_string(&ClientMessage::request(
        request_id,
        "file.upload.request",
        params.clone(),
    ))?;
    sink.send(Message::Text(text.into()))
        .await
        .context("send upload request")?;
    let metadata = json!({
        "mime": params
            .get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or("application/octet-stream"),
        "size": params.get("size").and_then(Value::as_u64).unwrap_or(0),
        "encoding": "binary",
        "modifiedAt": params.get("modifiedAt").and_then(Value::as_str).unwrap_or(""),
        "fileName": params.get("fileName").and_then(Value::as_str).unwrap_or(""),
    });
    sink.send(Message::Binary(
        encode_file_begin(request_id, &metadata)?.into(),
    ))
    .await
    .context("send upload begin")?;
    let mut file = tokio::fs::File::open(path)
        .await
        .with_context(|| format!("open upload file {}", path.display()))?;
    let mut buffer = vec![0u8; FILE_UPLOAD_CHUNK_BYTES];
    loop {
        let read = file.read(&mut buffer).await.context("read upload file")?;
        if read == 0 {
            break;
        }
        let frame = encode_file_frame(FILE_FRAME_CHUNK, request_id, &buffer[..read])?;
        sink.send(Message::Binary(frame.into()))
            .await
            .context("send upload chunk")?;
    }
    sink.send(Message::Binary(
        encode_file_frame(FILE_FRAME_END, request_id, &[])?.into(),
    ))
    .await
    .context("send upload end")?;
    Ok(())
}

/// Forward one parsed daemon message as a `ClientEvent`; false when the UI
/// channel is gone.
async fn forward_server_message(
    message: ServerMessage,
    host_id: &str,
    pending: &mut HashMap<String, String>,
    ev_tx: &mpsc::Sender<ClientEvent>,
    logger: &Logger,
) -> bool {
    match message {
        ServerMessage::Response { request_id, result } => {
            let method = pending.remove(&request_id).unwrap_or_default();
            ev_tx
                .send(ClientEvent::RpcResult {
                    host_id: host_id.to_owned(),
                    method,
                    request_id,
                    result,
                })
                .await
                .is_ok()
        }
        ServerMessage::Error {
            request_id,
            code,
            message,
            ..
        } => {
            let method = request_id
                .as_deref()
                .and_then(|id| pending.remove(id))
                .unwrap_or_default();
            ev_tx
                .send(ClientEvent::RpcError {
                    host_id: host_id.to_owned(),
                    method,
                    request_id,
                    code,
                    message,
                })
                .await
                .is_ok()
        }
        ServerMessage::Event { method, params } => {
            ev_tx
                .send(ClientEvent::Event {
                    host_id: host_id.to_owned(),
                    method,
                    params,
                })
                .await
                .is_ok()
        }
        ServerMessage::Status { .. } | ServerMessage::ServerInfo { .. } => true,
        ServerMessage::Unknown(value) => {
            logger.log(&format!(
                "unknown server message: {}",
                truncate_for_log(&value.to_string(), 500)
            ));
            true
        }
    }
}

/// Spawn a client task speaking the daemon protocol over a Hub `rpc` session
/// to a sibling node. `host_id` is the node id; events go to the shared UI
/// channel tagged with it. Retries with backoff until the task is aborted.
pub fn spawn_remote(
    account: crate::online::Account,
    host_id: String,
    node_id: String,
    label: String,
    logger: Logger,
    ev_tx: mpsc::Sender<ClientEvent>,
) -> (ClientHandle, tokio::task::JoinHandle<()>) {
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<ClientCommand>(128);
    let handle = ClientHandle { tx: cmd_tx };
    let task = tokio::spawn(async move {
        let mut attempt: u32 = 0;
        loop {
            let _ = ev_tx
                .send(ClientEvent::Connecting {
                    host_id: host_id.clone(),
                    url: label.clone(),
                    attempt,
                })
                .await;
            let reason = run_remote_once(
                &account,
                &host_id,
                &node_id,
                &label,
                &mut cmd_rx,
                &ev_tx,
                &logger,
            )
            .await;
            logger.log(&format!("remote {host_id} disconnected: {reason}"));
            if ev_tx
                .send(ClientEvent::Disconnected {
                    host_id: host_id.clone(),
                    reason,
                })
                .await
                .is_err()
            {
                break;
            }
            attempt = attempt.saturating_add(1);
            let delay = Duration::from_millis(match attempt {
                0 | 1 => 800,
                2 => 1500,
                3 => 3000,
                _ => 10_000,
            });
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                maybe = cmd_rx.recv() => {
                    if maybe.is_none() {
                        break;
                    }
                }
            }
        }
    });
    (handle, task)
}

async fn run_remote_once(
    account: &crate::online::Account,
    host_id: &str,
    node_id: &str,
    label: &str,
    cmd_rx: &mut mpsc::Receiver<ClientCommand>,
    ev_tx: &mpsc::Sender<ClientEvent>,
    logger: &Logger,
) -> String {
    use crate::online::hub::HubSessionEvent;

    let hello = match serde_json::to_string(&hello_json("ait-tui")) {
        Ok(text) => text,
        Err(error) => return format!("encode hello failed: {error}"),
    };
    let (session_handle, mut session_events) = match account
        .open_rpc(node_id, hello.into_bytes())
        .await
    {
        Ok(pair) => pair,
        Err(error) => return error,
    };
    // The accept payload is the peer daemon's server_info message.
    let accept = tokio::time::timeout(Duration::from_secs(30), session_events.recv()).await;
    let (info, connection_id, negotiated) = match accept {
        Ok(Some(HubSessionEvent::Accepted(payload))) => {
            match ServerMessage::from_slice(&payload) {
                Ok(ServerMessage::ServerInfo {
                    info,
                    connection_id,
                    negotiated_capabilities,
                }) => (info, connection_id, negotiated_capabilities),
                Ok(_) => {
                    session_handle.close().await;
                    return "unexpected first hub session message".to_owned();
                }
                Err(error) => {
                    session_handle.close().await;
                    return format!("invalid server_info from remote host: {error}");
                }
            }
        }
        Ok(Some(HubSessionEvent::Closed(code))) => {
            return format!("hub session closed during open: {code}");
        }
        Ok(Some(HubSessionEvent::Message(_))) => {
            session_handle.close().await;
            return "unexpected hub session message before accept".to_owned();
        }
        Ok(None) => return "hub session ended during open".to_owned(),
        Err(_) => {
            session_handle.close().await;
            return "timed out waiting for remote host accept".to_owned();
        }
    };
    if ev_tx
        .send(ClientEvent::Connected {
            host_id: host_id.to_owned(),
            url: label.to_owned(),
            server_info: info,
            connection_id,
            negotiated_capabilities: negotiated,
        })
        .await
        .is_err()
    {
        session_handle.close().await;
        return "ui channel closed".to_owned();
    }
    let reason = run_hub_session(
        &session_handle,
        &mut session_events,
        host_id,
        cmd_rx,
        ev_tx,
        logger,
    )
    .await;
    session_handle.close().await;
    reason
}

async fn run_hub_session(
    handle: &crate::online::hub::HubSessionHandle,
    session_events: &mut mpsc::Receiver<crate::online::hub::HubSessionEvent>,
    host_id: &str,
    cmd_rx: &mut mpsc::Receiver<ClientCommand>,
    ev_tx: &mpsc::Sender<ClientEvent>,
    logger: &Logger,
) -> String {
    use crate::online::hub::HubSessionEvent;

    let mut pending: HashMap<String, String> = HashMap::new();
    loop {
        tokio::select! {
            maybe = session_events.recv() => {
                match maybe {
                    Some(HubSessionEvent::Message(payload)) => {
                        let text = match String::from_utf8(payload) {
                            Ok(text) => text,
                            Err(_) => continue,
                        };
                        logger.log(&format!("<- [hub] {}", truncate_for_log(&text, 4000)));
                        let message = match ServerMessage::from_slice(text.as_bytes()) {
                            Ok(message) => message,
                            Err(error) => {
                                logger.log(&format!("invalid remote server JSON: {error}"));
                                continue;
                            }
                        };
                        if !forward_server_message(message, host_id, &mut pending, ev_tx, logger).await {
                            return "ui channel closed".to_owned();
                        }
                    }
                    Some(HubSessionEvent::Accepted(_)) => {}
                    Some(HubSessionEvent::Closed(code)) => {
                        return format!("hub session closed: {code}");
                    }
                    None => return "hub session stream ended".to_owned(),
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
                        logger.log(&format!("-> [hub] {}", truncate_for_log(&text, 4000)));
                        if let Err(error) = handle.send(text.into_bytes()).await {
                            return format!("hub send failed: {error}");
                        }
                        pending.insert(request_id, method);
                    }
                    // File upload is only wired for the local daemon session;
                    // hub sessions never receive Upload commands.
                    Some(ClientCommand::Upload { .. }) => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_frames_match_daemon_layout() {
        // Chunk/End mirror the daemon-side decoder test vector ("upload", [1,2,3]).
        let chunk = encode_file_frame(FILE_FRAME_CHUNK, "upload", &[1, 2, 3]).unwrap();
        assert_eq!(chunk, vec![0x11, 6, b'u', b'p', b'l', b'o', b'a', b'd', 1, 2, 3]);
        let end = encode_file_frame(FILE_FRAME_END, "upload", &[]).unwrap();
        assert_eq!(end, vec![0x12, 6, b'u', b'p', b'l', b'o', b'a', b'd']);

        let begin = encode_file_begin(
            "upload",
            &json!({"mime": "text/plain", "size": 3, "encoding": "binary", "modifiedAt": "now", "fileName": "data.bin"}),
        )
        .unwrap();
        assert_eq!(begin[0], FILE_FRAME_BEGIN);
        assert_eq!(begin[1], 6);
        assert_eq!(&begin[2..8], b"upload");
        let meta_len = u16::from_be_bytes([begin[8], begin[9]]) as usize;
        assert_eq!(meta_len, begin.len() - 10);
        let metadata: Value = serde_json::from_slice(&begin[10..]).unwrap();
        assert_eq!(metadata["mime"], "text/plain");
        assert_eq!(metadata["encoding"], "binary");
        assert_eq!(metadata["fileName"], "data.bin");

        assert!(encode_file_frame(FILE_FRAME_CHUNK, "", &[1]).is_err());
    }
}
