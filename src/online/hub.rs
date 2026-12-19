//! Minimal `ait-hub-v1` account link: receives the host list and keeps presence.
use super::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    net::TcpStream,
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
    socket: Socket,
    received: u64,
    version: Option<u64>,
    ping: Duration,
    last_pong: Instant,
    ping_counter: u64,
}

impl Link {
    async fn connect(access: &mut auth::Access) -> Result<Self, AccountError> {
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
        Ok(Self {
            socket,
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
        write(&mut self.socket, &json!({"t":"ack","a":seq}), &[])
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
                result = read(&mut self.socket) => {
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
                    write(
                        &mut self.socket,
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

pub(super) async fn run(access: &mut auth::Access, state: &tokio::sync::watch::Sender<Snapshot>) {
    let mut failures = 0u32;
    loop {
        let result = match timeout(Duration::from_secs(30), Link::connect(access)).await {
            Ok(Ok(mut link)) => {
                let result = link.serve(state).await;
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
            if error.status == 401 || error.code == "unauthorized" {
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
