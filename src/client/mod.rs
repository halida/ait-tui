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
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

use protocol::{
    AgentListResult, ClientMessage, ServerMessage, TimelinePage, WorkspaceListResult, hello_json,
};

pub type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Daemon messages can legitimately carry large timelines/uploads, but bound
/// them well below tungstenite's 64 MiB / 16 MiB defaults.
const DAEMON_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const DAEMON_MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Explicit WebSocket limits for the direct daemon connection.
pub fn daemon_websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(DAEMON_MAX_MESSAGE_BYTES))
        .max_frame_size(Some(DAEMON_MAX_FRAME_BYTES))
}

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
            match open_log_file_secure(path.as_ref()) {
                Some(file) => *slot = Some(file),
                None => return,
            }
        }
        if let Some(file) = slot.as_mut() {
            let stamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
            let _ = writeln!(file, "[{stamp}] {message}");
            let _ = file.flush();
        }
    }
}

fn open_log_file_secure(path: &Path) -> Option<File> {
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && !meta.file_type().is_file()
    {
        return None;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    Some(file)
}

pub fn sanitize_url_for_log(raw: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(raw) else {
        return raw.split('?').next().unwrap_or(raw).to_owned();
    };
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.set_query(None);
    parsed.set_fragment(None);
    parsed.to_string()
}

pub fn summarize_client_event(event: &ClientEvent) -> String {
    match event {
        ClientEvent::Connecting {
            host_id,
            url,
            attempt,
        } => format!(
            "Connecting host={host_id} attempt={attempt} url={}",
            sanitize_url_for_log(url)
        ),
        ClientEvent::Connected {
            host_id,
            url,
            connection_id,
            negotiated_capabilities,
            ..
        } => format!(
            "Connected host={host_id} conn={connection_id} caps={} url={}",
            negotiated_capabilities.len(),
            sanitize_url_for_log(url)
        ),
        ClientEvent::Disconnected { host_id, reason } => {
            format!("Disconnected host={host_id} reason={reason}")
        }
        ClientEvent::RpcResult {
            host_id,
            method,
            request_id,
            ..
        } => format!("RpcResult host={host_id} method={method} id={request_id}"),
        ClientEvent::RpcError {
            host_id,
            method,
            request_id,
            code,
            message,
        } => format!(
            "RpcError host={host_id} method={method} id={} code={code} msg_len={}",
            request_id.as_deref().unwrap_or("-"),
            message.len()
        ),
        ClientEvent::Event {
            host_id, method, ..
        } => format!("Event host={host_id} method={method}"),
    }
}

fn summarize_server_message(message: &ServerMessage, bytes: usize) -> String {
    match message {
        ServerMessage::Response { request_id, .. } => {
            format!("response id={request_id} ({bytes} bytes)")
        }
        ServerMessage::Error {
            request_id, code, ..
        } => format!(
            "error id={} code={code} ({bytes} bytes)",
            request_id.as_deref().unwrap_or("-")
        ),
        ServerMessage::Event { method, .. } => {
            format!("event method={method} ({bytes} bytes)")
        }
        ServerMessage::Status { .. } => format!("status ({bytes} bytes)"),
        ServerMessage::ServerInfo { connection_id, .. } => {
            format!("server_info conn={connection_id} ({bytes} bytes)")
        }
        ServerMessage::Unknown(_) => format!("unknown ({bytes} bytes)"),
    }
}

#[derive(Debug, Clone)]
pub enum ClientCommand {
    Request {
        request_id: String,
        method: String,
        params: Value,
    },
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
            let safe_url = sanitize_url_for_log(&url);
            logger.log(&format!("connecting to {safe_url} (attempt {attempt})"));
            match connect_and_handshake(&url, token.as_deref(), &logger).await {
                Ok((ws, handshake)) => {
                    attempt = 0;
                    logger.log(&format!(
                        "connected {safe_url} connection_id={}",
                        handshake.connection_id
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
    let modern = hello_json("ait-tui");
    match handshake_with_hello(url, token, logger, modern).await {
        Ok(pair) => Ok(pair),
        Err(error) if should_retry_legacy_handshake(&error) => {
            logger.log(&format!(
                "single-connection handshake rejected ({error:#}); retrying legacy hello"
            ));
            handshake_with_hello(
                url,
                token,
                logger,
                protocol::legacy_hello_json("ait-tui"),
            )
            .await
            .with_context(|| format!("legacy handshake failed after {error:#}"))
        }
        Err(error) => Err(error),
    }
}

fn should_retry_legacy_handshake(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}");
    text.contains("handshake rejected")
        || text.contains("connection closed during handshake")
        || text.contains("read handshake frame")
        || text.contains("send hello")
        || text.contains("timed out waiting for server_info")
}

async fn handshake_with_hello(
    url: &str,
    token: Option<&str>,
    logger: &Logger,
    hello: Value,
) -> Result<(WsStream, Handshake)> {
    let mut request = url
        .into_client_request()
        .with_context(|| format!("invalid WebSocket URL: {url}"))?;
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        let header = HeaderValue::from_str(&format!("Bearer {token}"))
            .context("token contains invalid header characters")?;
        request.headers_mut().insert("Authorization", header);
    }
    let (mut ws, _response) =
        connect_async_with_config(request, Some(daemon_websocket_config()), false)
            .await
            .with_context(|| format!("connect WebSocket {url}"))?;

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
                        let message = match ServerMessage::from_slice(raw.as_bytes()) {
                            Ok(message) => {
                                logger.log(&format!(
                                    "<- {}",
                                    summarize_server_message(&message, raw.len())
                                ));
                                message
                            }
                            Err(error) => {
                                logger.log(&format!(
                                    "invalid server JSON ({} bytes): {error}",
                                    raw.len()
                                ));
                                continue;
                            }
                        };
                        if !forward_server_message(message, host_id, &mut pending, ev_tx)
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
                    Some(ClientCommand::Request {
                        request_id,
                        method,
                        params,
                    }) => {
                        let message = ClientMessage::request(&request_id, &method, params);
                        let text = match serde_json::to_string(&message) {
                            Ok(text) => text,
                            Err(error) => {
                                logger.log(&format!("encode request failed: {error}"));
                                continue;
                            }
                        };
                        logger.log(&format!(
                            "-> request method={method} id={request_id} ({} bytes)",
                            text.len()
                        ));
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
        ServerMessage::Status { .. }
        | ServerMessage::ServerInfo { .. }
        | ServerMessage::Unknown(_) => true,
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
                        let message = match ServerMessage::from_slice(text.as_bytes()) {
                            Ok(message) => {
                                logger.log(&format!(
                                    "<- [hub] {}",
                                    summarize_server_message(&message, text.len())
                                ));
                                message
                            }
                            Err(error) => {
                                logger.log(&format!(
                                    "invalid remote server JSON ({} bytes): {error}",
                                    text.len()
                                ));
                                continue;
                            }
                        };
                        if !forward_server_message(message, host_id, &mut pending, ev_tx).await {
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
                    Some(ClientCommand::Request {
                        request_id,
                        method,
                        params,
                    }) => {
                        let message = ClientMessage::request(&request_id, &method, params);
                        let text = match serde_json::to_string(&message) {
                            Ok(text) => text,
                            Err(error) => {
                                logger.log(&format!("encode request failed: {error}"));
                                continue;
                            }
                        };
                        logger.log(&format!(
                            "-> [hub] request method={method} id={request_id} ({} bytes)",
                            text.len()
                        ));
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
    out.push_str(&format!("URL: {}\n", sanitize_probe_text(url)));
    out.push_str(&format!(
        "Server: version={} connection_id={} negotiated_capabilities={}\n",
        sanitize_probe_text(version),
        sanitize_probe_text(&handshake.connection_id),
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
        out.push_str(&probe_workspace_line(workspace));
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
        out.push_str(&probe_agent_line(agent));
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
            sanitize_probe_text(&agent.display_title()),
            sanitize_probe_text(&agent.id),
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
            out.push_str(&probe_timeline_line(entry));
        }
    } else {
        out.push_str("Timeline: skipped (no active agents)\n");
    }
    let _ = ws.close(None).await;
    Ok(out)
}

/// Strip terminal escape sequences (CSI/OSC and other ESC sequences) and
/// control characters from untrusted daemon strings before printing them.
pub fn sanitize_probe_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => match chars.peek().copied() {
                Some('[') | Some('\u{009b}') => {
                    chars.next();
                    skip_csi_body(&mut chars);
                }
                Some(']') | Some('\u{009d}') => {
                    chars.next();
                    skip_osc_body(&mut chars);
                }
                Some(next) if ('\x20'..='\x7e').contains(&next) => {
                    chars.next();
                }
                _ => {}
            },
            '\u{009b}' => skip_csi_body(&mut chars),
            '\u{009d}' => skip_osc_body(&mut chars),
            _ if ch.is_control() => {
                if matches!(ch, '\n' | '\r' | '\t') {
                    out.push(' ');
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

fn skip_csi_body(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    for next in chars.by_ref() {
        if ('\x40'..='\x7e').contains(&next) {
            break;
        }
        if !('\x20'..='\x3f').contains(&next) {
            break;
        }
    }
}

fn skip_osc_body(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(next) = chars.next() {
        if next == '\x07' {
            break;
        }
        if next == '\x1b' {
            if chars.peek() == Some(&'\\') {
                chars.next();
            }
            break;
        }
    }
}

pub fn probe_workspace_line(workspace: &protocol::Workspace) -> String {
    format!(
        "  - {} [{}] ({}) {}\n",
        sanitize_probe_text(workspace.display_name()),
        sanitize_probe_text(&workspace.id),
        sanitize_probe_text(&workspace.workspace_directory),
        sanitize_probe_text(&workspace_status_suffix(workspace))
    )
}

pub fn probe_agent_line(agent: &protocol::AgentSnapshot) -> String {
    format!(
        "  - {} [{} · {}] id={} workspace={} pending={}\n",
        sanitize_probe_text(&agent.display_title()),
        sanitize_probe_text(&agent.provider),
        sanitize_probe_text(&agent.status),
        sanitize_probe_text(&agent.id),
        sanitize_probe_text(agent.workspace_id.as_deref().unwrap_or("-")),
        agent.pending_permissions.len()
    )
}

pub fn probe_timeline_line(entry: &protocol::TimelineEntry) -> String {
    format!(
        "  - [{}..{}] {}: {}\n",
        entry.seq_start,
        entry.seq_end,
        sanitize_probe_text(entry.item_type()),
        preview_item(&entry.item)
    )
}

fn workspace_status_suffix(workspace: &protocol::Workspace) -> String {
    if workspace.labels.is_empty() {
        String::new()
    } else {
        let labels = workspace
            .labels
            .iter()
            .map(|label| sanitize_probe_text(label))
            .collect::<Vec<_>>()
            .join(",");
        format!("labels={labels}")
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
    let sanitized = sanitize_probe_text(text);
    let flat = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: String = flat.chars().take(90).collect();
    if chars.is_empty() {
        "(no text)".to_owned()
    } else if flat.chars().count() > chars.chars().count() {
        format!("{chars}…")
    } else {
        chars
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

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

    #[test]
    fn logger_creates_0600_file_and_refuses_symlinks() {
        let dir = std::env::temp_dir().join(format!("ait-tui-logger-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let log_path = dir.join("client.log");
        let logger = Logger::new(Some(log_path.clone()));
        logger.log("hello meta");
        let content = std::fs::read_to_string(&log_path).unwrap();
        assert!(content.contains("hello meta"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&log_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);

            // Existing regular file with wider permissions gets tightened to 0600 on open.
            let loose_path = dir.join("loose.log");
            std::fs::write(&loose_path, "old\n").unwrap();
            std::fs::set_permissions(&loose_path, std::fs::Permissions::from_mode(0o644)).unwrap();
            let loose_logger = Logger::new(Some(loose_path.clone()));
            loose_logger.log("tightened");
            let tight_mode = std::fs::metadata(&loose_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(tight_mode, 0o600);

            // Symlink target must not be followed or written.
            let victim = dir.join("victim.txt");
            std::fs::write(&victim, "keep").unwrap();
            let link_path = dir.join("link.log");
            std::os::unix::fs::symlink(&victim, &link_path).unwrap();
            let link_logger = Logger::new(Some(link_path));
            link_logger.log("should not write");
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_summaries_omit_payload_secrets_and_file_contents() {
        let msg = ServerMessage::Response {
            request_id: "req-1".to_owned(),
            result: json!({
                "content": "SECRET_FILE_CONTENT_SHOULD_NOT_APPEAR",
                "diff": "+API_KEY=sk-12345"
            }),
        };
        let msg_summary = summarize_server_message(&msg, 128);
        assert!(msg_summary.contains("response id=req-1 (128 bytes)"));
        assert!(!msg_summary.contains("SECRET_FILE_CONTENT_SHOULD_NOT_APPEAR"));
        assert!(!msg_summary.contains("sk-12345"));

        let ev = ClientEvent::RpcResult {
            host_id: "local".to_owned(),
            method: "fs.explorer.request".to_owned(),
            request_id: "req-1".to_owned(),
            result: json!({ "content": "SECRET_FILE_CONTENT_SHOULD_NOT_APPEAR" }),
        };
        let ev_summary = summarize_client_event(&ev);
        assert!(ev_summary.contains("RpcResult host=local method=fs.explorer.request id=req-1"));
        assert!(!ev_summary.contains("SECRET_FILE_CONTENT_SHOULD_NOT_APPEAR"));

        let err_ev = ClientEvent::RpcError {
            host_id: "local".to_owned(),
            method: "bot.memory.get.request".to_owned(),
            request_id: Some("req-2".to_owned()),
            code: "failed".to_owned(),
            message: "PRIVATE_MEMORY_TEXT".to_owned(),
        };
        let err_summary = summarize_client_event(&err_ev);
        assert!(err_summary.contains("code=failed"));
        assert!(!err_summary.contains("PRIVATE_MEMORY_TEXT"));

        assert_eq!(
            sanitize_url_for_log("https://user:pass@ait.example.com/v1/ws?token=abc#frag"),
            "https://ait.example.com/v1/ws"
        );
    }

    #[test]
    fn daemon_websocket_config_sets_message_and_frame_limits() {
        let config = daemon_websocket_config();
        let max_message = config
            .max_message_size
            .expect("daemon max_message_size must be set");
        let max_frame = config
            .max_frame_size
            .expect("daemon max_frame_size must be set");
        assert_eq!(max_message, 16 * 1024 * 1024);
        assert_eq!(max_frame, 4 * 1024 * 1024);
        assert!(max_frame <= max_message);
    }

    #[test]
    fn probe_output_strips_terminal_escapes_and_controls() {
        let evil = "\x1b[31mred\x1b[0m\x1b]52;c;Zm9v\x07 \x07\x00\x7ftext";
        let clean = sanitize_probe_text(evil);
        assert_eq!(clean, "red text");
        assert!(!clean.chars().any(char::is_control));
        assert_eq!(sanitize_probe_text("a\nb\tc"), "a b c");
        assert_eq!(sanitize_probe_text("a\x1b]0;title\x1b\\b"), "ab");
        assert_eq!(sanitize_probe_text("a\u{009b}31mb"), "ab");

        let preview = preview_item(&json!({ "text": evil }));
        assert_eq!(preview, "red text");
        assert!(!preview.contains('\x1b'));
        assert!(!preview.contains("[31m"));
        assert!(!preview.contains("52;"));

        let workspace = protocol::Workspace::from_value(&json!({
            "id": format!("ws-{evil}"),
            "name": "ignored",
            "title": evil,
            "workspaceDirectory": format!("/tmp/{evil}"),
            "labels": [evil]
        }))
        .unwrap();
        let workspace_line = probe_workspace_line(&workspace);
        assert!(workspace_line.contains("red text"));
        assert!(!workspace_line.contains('\x1b'));
        assert!(!workspace_line.contains("[31m"));
        assert!(!workspace_line.contains("52;"));
        assert!(
            workspace_line
                .chars()
                .all(|ch| ch == '\n' || !ch.is_control())
        );

        let agent = protocol::AgentSnapshot::from_value(&json!({
            "id": format!("agent-{evil}"),
            "provider": format!("provider-{evil}"),
            "status": format!("status-{evil}"),
            "title": evil,
            "workspaceId": format!("ws-{evil}")
        }))
        .unwrap();
        let agent_line = probe_agent_line(&agent);
        assert!(agent_line.contains("red text"));
        assert!(!agent_line.contains('\x1b'));
        assert!(!agent_line.contains("[31m"));
        assert!(!agent_line.contains("52;"));
        assert!(agent_line.chars().all(|ch| ch == '\n' || !ch.is_control()));

        let entry = protocol::TimelineEntry::from_value(&json!({
            "provider": "p",
            "seqStart": 1,
            "seqEnd": 2,
            "item": { "type": evil, "text": evil }
        }))
        .unwrap();
        let timeline_line = probe_timeline_line(&entry);
        assert!(timeline_line.contains("red text"));
        assert!(!timeline_line.contains('\x1b'));
        assert!(!timeline_line.contains("[31m"));
        assert!(!timeline_line.contains("52;"));
        assert!(
            timeline_line
                .chars()
                .all(|ch| ch == '\n' || !ch.is_control())
        );
    }
}
