//! Minimal `ait-hub-v1` account link: receives the host list, keeps presence,
//! and carries `rpc` sessions to sibling nodes (one business connection per
//! session, payloads are the remote daemon's protocol texts).
use super::*;
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex as StdMutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;
use tokio::{
    net::TcpStream,
    sync::{Mutex as TokioMutex, mpsc},
    time::{MissedTickBehavior, interval, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        http::{HeaderValue, header::AUTHORIZATION},
        protocol::WebSocketConfig,
    },
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const MAX_HEADER: usize = 4096;
const WINDOW: usize = 1024 * 1024;

pub(super) fn encode(header: &Value, body: &[u8]) -> Result<Message, String> {
    let serialized =
        serde_json::to_vec(header).map_err(|_| "Invalid Hub frame header.".to_owned())?;
    if serialized.len() > MAX_HEADER || body.len() > WINDOW {
        return Err("Hub frame exceeds the negotiated limits.".to_owned());
    }
    let mut bytes = Vec::with_capacity(2 + serialized.len() + body.len());
    bytes.extend_from_slice(&(serialized.len() as u16).to_be_bytes());
    bytes.extend_from_slice(&serialized);
    bytes.extend_from_slice(body);
    Ok(Message::binary(bytes))
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Value, &[u8]), String> {
    if bytes.len() < 2 {
        return Err("Truncated Hub frame.".to_owned());
    }
    let len = usize::from(u16::from_be_bytes([bytes[0], bytes[1]]));
    if !(1..=MAX_HEADER).contains(&len) || bytes.len() < 2 + len || bytes.len() - len - 2 > WINDOW {
        return Err("Invalid Hub frame length.".to_owned());
    }
    let header: Value = serde_json::from_slice(&bytes[2..2 + len])
        .map_err(|_| "Invalid Hub frame header.".to_owned())?;
    if !header["t"].is_string() {
        return Err("Missing Hub frame type.".to_owned());
    }
    Ok((header, &bytes[2 + len..]))
}

async fn write(socket: &mut Socket, header: &Value, body: &[u8]) -> Result<(), String> {
    let packet = encode(header, body)?;
    timeout(Duration::from_secs(12), socket.send(packet))
        .await
        .map_err(|_| "Hub write timed out.".to_owned())?
        .map_err(|_| "Hub write failed.".to_owned())
}

type HubWriter = Arc<TokioMutex<SplitSink<Socket, Message>>>;

async fn write_frame(
    writer: &HubWriter,
    header: &Value,
    body: &[u8],
) -> Result<(), String> {
    let packet = encode(header, body)?;
    let mut guard = writer.lock().await;
    timeout(Duration::from_secs(12), guard.send(packet))
        .await
        .map_err(|_| "Hub write timed out.".to_owned())?
        .map_err(|_| "Hub write failed.".to_owned())
}

/// What happened on one opened session, in arrival order.
#[derive(Debug)]
pub(crate) enum HubSessionEvent {
    /// The peer accepted; payload is its first business message (server_info).
    Accepted(Vec<u8>),
    Message(Vec<u8>),
    Closed(String),
}

/// Session registry and current-link writer shared between the account handle
/// and the link loop. Sessions are not resumed across reconnects: a dropped
/// link fails them all and callers reopen.
pub(crate) struct HubInner {
    writer: TokioMutex<Option<HubWriter>>,
    seq: AtomicU64,
    sessions: StdMutex<HashMap<uuid::Uuid, mpsc::Sender<HubSessionEvent>>>,
    pending: StdMutex<Vec<(uuid::Uuid, String, Vec<u8>)>>,
}

/// Sending side of one opened session; payloads are business texts.
#[derive(Clone)]
pub(crate) struct HubSessionHandle {
    id: uuid::Uuid,
    inner: Arc<HubInner>,
}

impl HubInner {
    pub(super) fn new() -> Self {
        Self {
            writer: TokioMutex::new(None),
            seq: AtomicU64::new(0),
            sessions: StdMutex::new(HashMap::new()),
            pending: StdMutex::new(Vec::new()),
        }
    }

    async fn write_sequenced(
        &self,
        writer: &HubWriter,
        header: &Value,
        payload: &[u8],
    ) -> Result<(), String> {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let mut header = header.clone();
        if let Some(object) = header.as_object_mut() {
            object.insert("seq".to_owned(), json!(seq));
        }
        write_frame(writer, &header, payload).await
    }

    /// Register a session to `target_node` and send its `open` frame carrying
    /// `hello` now, or queue the open until a link attaches.
    pub(super) async fn open(
        self: &Arc<Self>,
        target_node: &str,
        hello: Vec<u8>,
    ) -> Result<(HubSessionHandle, mpsc::Receiver<HubSessionEvent>), String> {
        let id = uuid::Uuid::new_v4();
        let (tx, rx) = mpsc::channel(64);
        self.sessions
            .lock()
            .map_err(|_| "Hub session registry poisoned.".to_owned())?
            .insert(id, tx);
        let handle = HubSessionHandle {
            id,
            inner: self.clone(),
        };
        let writer = self.writer.lock().await.clone();
        match writer {
            Some(writer) => {
                let header = json!({"t":"open","s":id.to_string(),"to":{"node":target_node}});
                self.write_sequenced(&writer, &header, &hello).await?;
            }
            None => {
                self.pending
                    .lock()
                    .map_err(|_| "Hub session registry poisoned.".to_owned())?
                    .push((id, target_node.to_owned(), hello));
            }
        }
        Ok((handle, rx))
    }

    async fn attach(&self, writer: HubWriter) {
        *self.writer.lock().await = Some(writer.clone());
        let pending: Vec<_> = self
            .pending
            .lock()
            .map(|mut pending| std::mem::take(&mut *pending))
            .unwrap_or_default();
        for (id, target, hello) in pending {
            let header = json!({"t":"open","s":id.to_string(),"to":{"node":target}});
            let _ = self.write_sequenced(&writer, &header, &hello).await;
        }
    }

    async fn detach(&self) {
        *self.writer.lock().await = None;
        self.seq.store(0, Ordering::SeqCst);
        if let Ok(mut sessions) = self.sessions.lock() {
            for (_, sender) in sessions.drain() {
                let _ = sender.try_send(HubSessionEvent::Closed("hub_disconnected".to_owned()));
            }
        }
        if let Ok(mut pending) = self.pending.lock() {
            pending.clear();
        }
    }

    fn route(&self, id: uuid::Uuid, event: HubSessionEvent) {
        let closed = matches!(event, HubSessionEvent::Closed(_));
        if let Ok(mut sessions) = self.sessions.lock() {
            if let Some(sender) = sessions.get(&id) {
                let _ = sender.try_send(event);
            }
            if closed {
                sessions.remove(&id);
            }
        }
    }
}

impl HubSessionHandle {
    /// Send one business payload (a daemon protocol text) to the peer.
    pub(crate) async fn send(&self, payload: Vec<u8>) -> Result<(), String> {
        let writer = self
            .inner
            .writer
            .lock()
            .await
            .clone()
            .ok_or_else(|| "Hub link is not connected.".to_owned())?;
        let header = json!({"t":"msg","s":self.id.to_string(),"pt":"text"});
        self.inner.write_sequenced(&writer, &header, &payload).await
    }

    pub(crate) async fn close(&self) {
        if let Some(writer) = self.inner.writer.lock().await.clone() {
            let header =
                json!({"t":"close","s":self.id.to_string(),"code":"closed"});
            let _ = self.inner.write_sequenced(&writer, &header, &[]).await;
        }
        if let Ok(mut sessions) = self.inner.sessions.lock() {
            sessions.remove(&self.id);
        }
    }
}

async fn read(socket: &mut Socket) -> Result<(Value, Vec<u8>), String> {
    loop {
        let frame = socket
            .next()
            .await
            .ok_or_else(|| "Hub link ended.".to_owned())?
            .map_err(|_| "Hub link failed.".to_owned())?;
        match frame {
            Message::Binary(data) => {
                let (header, payload) = decode(&data)?;
                return Ok((header, payload.to_vec()));
            }
            Message::Ping(_) => {
                let _ = socket.flush().await;
            }
            Message::Pong(_) => continue,
            Message::Close(_) => {
                return Err("The account service closed the connection.".to_owned());
            }
            _ => return Err("Expected an Ait Hub binary frame.".to_owned()),
        }
    }
}

struct Link {
    reader: SplitStream<Socket>,
    writer: HubWriter,
    inner: Arc<HubInner>,
    received: u64,
    version: Option<u64>,
    ping: Duration,
    last_pong: Instant,
    ping_counter: u64,
}

impl Link {
    async fn read_next(&mut self) -> Result<(Value, Vec<u8>), String> {
        loop {
            let frame = self
                .reader
                .next()
                .await
                .ok_or_else(|| "Hub link ended.".to_owned())?
                .map_err(|_| "Hub link failed.".to_owned())?;
            match frame {
                Message::Binary(data) => {
                    let (header, payload) = decode(&data)?;
                    return Ok((header, payload.to_vec()));
                }
                Message::Ping(payload) => {
                    let mut guard = self.writer.lock().await;
                    let _ = guard.send(Message::Pong(payload)).await;
                }
                Message::Pong(_) => continue,
                Message::Close(_) => {
                    return Err("The account service closed the connection.".to_owned());
                }
                _ => return Err("Expected an Ait Hub binary frame.".to_owned()),
            }
        }
    }

    async fn connect(
        access: &mut auth::Access,
        inner: &Arc<HubInner>,
        state: &tokio::sync::watch::Sender<Snapshot>,
    ) -> Result<Self, AccountError> {
        let ticket = access.ticket().await?;
        let mut url = url::Url::parse(&format!("{}/v1/hub", access.center))
            .map_err(|_| AccountError::new(400, "invalid_center", "Invalid service address."))?;
        url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
            .map_err(|_| AccountError::new(400, "invalid_center", "Invalid service address."))?;
        let mut request = url
            .as_str()
            .into_client_request()
            .map_err(|_| AccountError::new(400, "invalid_center", "Invalid service address."))?;
        let mut auth_header = HeaderValue::from_str(&format!("Bearer {ticket}"))
            .map_err(|_| AccountError::new(400, "invalid_hub", "Invalid Hub ticket."))?;
        auth_header.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, auth_header);
        let limit = Some(WINDOW + MAX_HEADER + 2);
        let config = WebSocketConfig::default()
            .max_message_size(limit)
            .max_frame_size(limit);
        let (mut socket, _) = connect_async_with_config(request, Some(config), true)
            .await
            .map_err(|_| AccountError::new(0, "hub", "Cannot connect to the Ait Hub."))?;
        write(
            &mut socket,
            &json!({"t":"hello","v":1,"resume":null,"f":FEATURES}),
            &[],
        )
        .await
        .map_err(|message| AccountError::new(0, "hub", message))?;
        let (welcome, _) = read(&mut socket)
            .await
            .map_err(|message| AccountError::new(0, "hub", message))?;
        if welcome["t"] != "welcome"
            || welcome["v"] != 1
            || welcome["resumed"] != false
            || welcome["node_id"] != access.node
            || !welcome["resume_token"].is_string()
        {
            return Err(AccountError::new(
                502,
                "invalid_hub",
                "Invalid Hub welcome or node identity.",
            ));
        }
        if !FEATURES.iter().all(|feature| {
            welcome["f"]
                .as_array()
                .is_some_and(|all| all.iter().any(|value| value == *feature))
        }) {
            return Err(AccountError::new(
                502,
                "invalid_hub",
                "The account service is missing Hub capabilities.",
            ));
        }
        let ping = Duration::from_secs(welcome["ping_seconds"].as_u64().unwrap_or(20).clamp(1, 60));
        write(&mut socket, &json!({"t":"state","visible":true}), &[])
            .await
            .map_err(|message| AccountError::new(0, "hub", message))?;
        if !access.node.is_empty() {
            let own_node = access.node.clone();
            state.send_modify(|snapshot| snapshot.own_node = Some(own_node));
        }
        let (sink, stream) = socket.split();
        let writer: HubWriter = Arc::new(TokioMutex::new(sink));
        inner.attach(writer.clone()).await;
        Ok(Self {
            reader: stream,
            writer,
            inner: inner.clone(),
            received: 0,
            version: None,
            ping,
            last_pong: Instant::now(),
            ping_counter: 0,
        })
    }

    async fn handle(
        &mut self,
        header: Value,
        body: Vec<u8>,
        state: &tokio::sync::watch::Sender<Snapshot>,
    ) -> Result<(), AccountError> {
        let kind = header["t"].as_str().unwrap_or_default();
        match kind {
            "error" => {
                return Err(AccountError::new(
                    502,
                    "hub",
                    "The account service rejected this Hub link.",
                ));
            }
            "pong" => {
                if header["n"] == self.ping_counter {
                    self.last_pong = Instant::now();
                }
                return Ok(());
            }
            "ack" => return Ok(()),
            _ => {}
        }
        let Some(seq) = header["seq"].as_u64() else {
            return Ok(());
        };
        if seq <= self.received {
            return Ok(());
        }
        self.received = seq;
        write_frame(&self.writer, &json!({"t":"ack","a":seq}), &[])
            .await
            .map_err(|message| AccountError::new(0, "hub", message))?;
        if kind == "hosts" {
            let list: Value = serde_json::from_slice(&body)
                .map_err(|_| AccountError::new(502, "invalid_hub", "Invalid Hub host list."))?;
            let ver = header["ver"].as_u64().ok_or_else(|| {
                AccountError::new(502, "invalid_hub", "Missing Hub host-list version.")
            })?;
            let full = header["full"] == true;
            state.send_modify(|snapshot| {
                if full {
                    snapshot.hosts =
                        serde_json::from_value(list["hosts"].clone()).unwrap_or_default();
                } else {
                    if let Some(remove) = list["remove"].as_array() {
                        snapshot
                            .hosts
                            .retain(|host| !remove.iter().any(|id| id == &host.host_id));
                    }
                    if let Some(upsert) = list["upsert"].as_array() {
                        for value in upsert {
                            if let Ok(host) = serde_json::from_value::<Host>(value.clone()) {
                                snapshot
                                    .hosts
                                    .retain(|current| current.host_id != host.host_id);
                                snapshot.hosts.push(host);
                            }
                        }
                    }
                }
                snapshot.hosts.retain(|host| !host.host_id.is_empty());
                snapshot
                    .hosts
                    .sort_by_cached_key(|host| (!host.online(), host.name.to_lowercase()));
                snapshot.phase = Phase::Online;
                snapshot.browser_url = None;
            });
            self.version = Some(ver);
            return Ok(());
        }
        // Session frames for sessions this client opened on sibling nodes.
        if matches!(kind, "accept" | "msg" | "close")
            && let Some(id) = header["s"]
                .as_str()
                .and_then(|text| uuid::Uuid::parse_str(text).ok())
        {
            let event = match kind {
                "accept" => HubSessionEvent::Accepted(body),
                "msg" => HubSessionEvent::Message(body),
                _ => HubSessionEvent::Closed(
                    header["code"].as_str().unwrap_or("closed").to_owned(),
                ),
            };
            self.inner.route(id, event);
        }
        Ok(())
    }

    async fn serve(
        &mut self,
        state: &tokio::sync::watch::Sender<Snapshot>,
    ) -> Result<(), AccountError> {
        let mut timer = interval(self.ping);
        timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let start = Instant::now();
        loop {
            tokio::select! {
                result = self.read_next() => {
                    let (header, body) = result.map_err(|message| AccountError::new(0, "hub", message))?;
                    self.handle(header, body, state).await?;
                }
                _ = timer.tick() => {
                    if !(self.version.is_some() || start.elapsed() < Duration::from_secs(35)) {
                        return Err(AccountError::new(0, "hub", "Timed out waiting for the online hosts."));
                    }
                    if self.last_pong.elapsed() > self.ping * 2 + Duration::from_secs(15) {
                        return Err(AccountError::new(0, "hub", "Hub heartbeat expired."));
                    }
                    self.ping_counter += 1;
                    write_frame(
                        &self.writer,
                        &json!({"t":"ping","n":self.ping_counter}),
                        &[],
                    )
                    .await
                    .map_err(|message| AccountError::new(0, "hub", message))?;
                }
            }
        }
    }
}

/// A 401 with `node_session_expired` / `registration_expired` only means the
/// transient node session was discarded (e.g. center restart or long offline);
/// `Access::ticket` already cleared `node_session` so the next retry can
/// re-register with the still-valid user JWT.
pub(super) fn is_fatal_auth_error(error: &AccountError) -> bool {
    let session_expired = matches!(
        error.code.as_str(),
        "node_session_expired" | "registration_expired"
    );
    !session_expired && (error.status == 401 || error.code == "unauthorized")
}

pub(super) async fn run(
    access: &mut auth::Access,
    state: &tokio::sync::watch::Sender<Snapshot>,
    inner: &Arc<HubInner>,
) {
    let mut failures = 0u32;
    loop {
        let result = match timeout(Duration::from_secs(30), Link::connect(access, inner, state)).await {
            Ok(Ok(mut link)) => {
                let result = link.serve(state).await;
                inner.detach().await;
                if link.version.is_some() {
                    failures = 0;
                }
                result
            }
            Ok(Err(error)) => Err(error),
            Err(_) => Err(AccountError::new(
                0,
                "hub_timeout",
                "Account service timed out.",
            )),
        };
        if let Err(error) = result {
            if is_fatal_auth_error(&error) {
                state.send_modify(|snapshot| {
                    snapshot.phase = Phase::Failed(error.message);
                    snapshot.hosts.clear();
                });
                return;
            }
            failures += 1;
            state.send_modify(|snapshot| {
                snapshot.phase = Phase::Retrying(error.message);
                snapshot.hosts.clear();
            });
        }
        tokio::time::sleep(Duration::from_secs(1 << failures.min(5))).await;
    }
}
