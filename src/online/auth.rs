//! Ait native browser sign-in. Only the owning task ever receives the access token.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, Method, redirect::Policy};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::timeout,
};
use url::Url;

use super::{AccountError, FEATURES, LoginMode, Snapshot, valid_id};

pub const DEFAULT_CENTER: &str = "https://aitapp.cn/api";
pub const GLOBAL_CENTER: &str = "https://hub.ait-app.com/api";

pub fn normalize(value: &str) -> Result<String, String> {
    let center = if value.trim().is_empty() {
        DEFAULT_CENTER
    } else {
        value.trim()
    };
    let url =
        Url::parse(center).map_err(|_| "Enter an account service URL with https://".to_owned())?;
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(url.has_host()
        && (url.scheme() == "https" || (url.scheme() == "http" && loopback))
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    {
        return Err(
            "Use HTTPS without credentials or query parameters. HTTP is supported only on loopback."
                .to_owned(),
        );
    }
    if url.scheme() == "https" && matches!(url.path(), "" | "/") {
        match url.host_str() {
            Some("aitapp.cn" | "www.aitapp.cn") => return Ok(DEFAULT_CENTER.to_owned()),
            Some("hub.ait-app.com") => return Ok(GLOBAL_CENTER.to_owned()),
            _ => {}
        }
    }
    let normalized = url.as_str().trim_end_matches('/');
    Ok(match normalized {
        "https://dash.ait-app.com:8443/api" | "https://aitapp.cn:8443/api" => DEFAULT_CENTER,
        _ => normalized,
    }
    .to_owned())
}

fn secret() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Random generator unavailable".to_owned())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// OAuth `state`: 128 bits of randomness is plenty for a single-use,
/// 10-minute CSRF token, and base64url keeps it to 22 chars instead of the
/// 64-char hex form — that alone shortens the sign-in URL by 42 chars.
pub(super) fn state_secret() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Random generator unavailable".to_owned())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(super) enum Callback {
    Code(String),
    Denied(String),
}

fn parse_callback_url(url: &Url, state: &str) -> Option<Callback> {
    if url.fragment().is_some() {
        return None;
    }
    let fields = |key: &str| {
        url.query_pairs()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<String>>()
    };
    if fields("state").as_slice() != [state] {
        return None;
    }
    match (fields("code").as_slice(), fields("error").as_slice()) {
        ([code], []) if code.len() == 64 && code.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Some(Callback::Code(code.clone()))
        }
        ([], [error])
            if (1..=80).contains(&error.len())
                && error.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') =>
        {
            Some(Callback::Denied(error.clone()))
        }
        _ => None,
    }
}

pub(super) fn callback(path: &str, state: &str) -> Option<Callback> {
    if !path.starts_with("/auth/callback?") || path.contains('#') {
        return None;
    }
    let url = Url::parse(&format!("http://127.0.0.1{path}")).ok()?;
    parse_callback_url(&url, state)
}

/// Accept either a full redirected URL or its `?code=...&state=...` query.
pub(super) fn callback_input(input: &str, state: &str) -> Option<Callback> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let url = if input.starts_with("http://") || input.starts_with("https://") {
        Url::parse(input).ok()?
    } else if input.starts_with('?') {
        Url::parse(&format!("http://127.0.0.1/{input}")).ok()?
    } else if input.contains("code=") || input.contains("error=") {
        Url::parse(&format!("http://127.0.0.1/?{input}")).ok()?
    } else {
        return None;
    };
    parse_callback_url(&url, state)
}

fn landing_url(center: &str) -> Result<String, AccountError> {
    let mut url = Url::parse(center).map_err(|_| {
        AccountError::new(400, "invalid_center", "Invalid account service address.")
    })?;
    url.set_path("/dash");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string())
}

pub(crate) fn login_error(code: &str) -> String {
    match code {
        "account_expired" => {
            "Your account has expired. Contact your administrator to renew access.".to_owned()
        }
        "contact_verification_required" => {
            "Bind and verify your phone number or email in the account center, then sign in again."
                .to_owned()
        }
        "email_verification_required" => {
            "Bind and verify your email in the account center, then sign in again.".to_owned()
        }
        "account_link_required" => {
            "This email has an existing AIT account. Sign in to the web console with its original password and link unified login in Settings."
                .to_owned()
        }
        "authing_cancelled" => "Sign-in cancelled.".to_owned(),
        "authing_unavailable" => {
            "The sign-in service is temporarily unavailable. Try again later.".to_owned()
        }
        _ => "Sign-in did not complete. Start a new sign-in from AIT.".to_owned(),
    }
}

async fn handle(
    mut socket: TcpStream,
    host: &str,
    state: &str,
) -> Result<Option<Callback>, String> {
    let mut bytes = [0u8; 8192];
    let mut count = 0;
    while count < bytes.len() {
        let n = socket
            .read(&mut bytes[count..])
            .await
            .map_err(|_| "Failed to read sign-in callback.".to_owned())?;
        if n == 0 {
            break;
        }
        count += n;
        if bytes[..count].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let req = std::str::from_utf8(&bytes[..count]).map_err(|_| "Invalid callback.".to_owned())?;
    let mut lines = req.lines();
    let mut first = lines.next().unwrap_or_default().split_ascii_whitespace();
    let hosts = lines
        .take_while(|s| !s.is_empty())
        .filter_map(|l| l.split_once(':'))
        .filter_map(|(k, v)| k.eq_ignore_ascii_case("host").then_some(v.trim()))
        .collect::<Vec<_>>();
    let answer = if req.contains("\r\n\r\n") && hosts == [host] && first.next() == Some("GET") {
        first.next().and_then(|path| callback(path, state))
    } else {
        None
    };
    let (status, text) = match &answer {
        Some(Callback::Code(_)) => (
            "200 OK",
            "Return to Ait TUI to finish signing in. You can close this tab.",
        ),
        Some(Callback::Denied(_)) => (
            "200 OK",
            "Sign-in was not completed. You can return to Ait TUI.",
        ),
        None => (
            "400 Bad Request",
            "This callback is not valid for the current sign-in.",
        ),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n\r\n{text}",
        text.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
    Ok(answer)
}

async fn receive_manual_code(
    callback_rx: &mut mpsc::Receiver<String>,
    state_secret: String,
    state: &tokio::sync::watch::Sender<Snapshot>,
) -> Result<String, String> {
    loop {
        let Some(input) = callback_rx.recv().await else {
            return Err("Sign-in cancelled.".to_owned());
        };
        state.send_modify(|snapshot| snapshot.callback_error = None);
        match callback_input(&input, &state_secret) {
            Some(Callback::Code(code)) => return Ok(code),
            Some(Callback::Denied(error)) => return Err(login_error(&error)),
            None => state.send_modify(|snapshot| {
                snapshot.callback_error = Some(
                    "Invalid callback URL. Paste the full URL from the browser address bar, including code and state."
                        .to_owned(),
                );
            }),
        }
    }
}

async fn receive_code(listener: TcpListener, state: String) -> Result<String, String> {
    let host = listener
        .local_addr()
        .map_err(|_| "Could not read sign-in listener address.".to_owned())?
        .to_string();
    loop {
        let (socket, _) = listener
            .accept()
            .await
            .map_err(|_| "Could not accept sign-in callback.".to_owned())?;
        if let Ok(Ok(Some(answer))) =
            timeout(Duration::from_secs(3), handle(socket, &host, &state)).await
        {
            return match answer {
                Callback::Code(code) => Ok(code),
                Callback::Denied(error) => Err(login_error(&error)),
            };
        }
    }
}

pub(super) async fn request(
    client: &Client,
    url: String,
    token: Option<&str>,
    method: Method,
    data: Option<Value>,
) -> Result<Value, AccountError> {
    let mut request = client
        .request(method, &url)
        .header("Content-Type", "application/json");
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if let Some(data) = data {
        request = request.json(&data);
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| AccountError::new(0, "network", "Cannot reach the account service."))?;
    let status = response.status().as_u16();
    if status == 204 {
        return Ok(Value::Null);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| AccountError::new(0, "network", "Cannot read the account response."))?
    {
        if bytes.len() + chunk.len() > 1_048_576 {
            return Err(AccountError::new(
                status,
                "invalid_response",
                "Account response exceeds 1 MiB.",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = if bytes.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| {
            AccountError::new(
                status,
                "invalid_response",
                format!(
                    "The account service returned a non-JSON response ({url}). Check that the service address is the API base, such as https://aitapp.cn/api."
                ),
            )
        })?
    };
    if !(200..=299).contains(&status) {
        let message = value["error"]["message"]
            .as_str()
            .filter(|message| !message.trim().is_empty())
            .unwrap_or("Account service request failed.");
        let code = value["error"]["code"]
            .as_str()
            .unwrap_or("request_failed")
            .to_owned();
        return Err(AccountError::new(status, &code, message));
    }
    Ok(value)
}

pub(super) fn client() -> Result<Client, AccountError> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| AccountError::new(0, "client", "Cannot initialize the account client."))
}

pub(super) async fn login_methods(client: &Client, center: &str) -> Result<bool, AccountError> {
    let options = request(
        client,
        format!("{center}/v1/auth/providers"),
        None,
        Method::GET,
        None,
    )
    .await?;
    Ok(options["authing_enabled"] == true && options["native_login_enabled"] == true)
}

#[derive(Clone)]
pub(super) struct Access {
    pub center: String,
    pub display_name: String,
    pub expires: Instant,
    pub account_expires_at: Option<String>,
    client: Client,
    token: String,
    installation: String,
    registration: String,
    node_session: String,
    pub node: String,
    grant: Option<String>,
}

impl Access {
    pub(super) async fn login(
        center: String,
        installation: String,
        mode: LoginMode,
        mut callback_rx: mpsc::Receiver<String>,
        state: &tokio::sync::watch::Sender<Snapshot>,
    ) -> Result<Self, AccountError> {
        let client = client()?;
        let hosted = match login_methods(&client, &center).await {
            Ok(hosted) => hosted,
            Err(error) if error.status == 404 => {
                return Err(AccountError::new(
                    404,
                    "unsupported_login",
                    format!(
                        "The account service at {center} has no /v1/auth/providers endpoint. Update the service or check the API base URL."
                    ),
                ));
            }
            Err(error) => return Err(error),
        };
        if !hosted {
            return Err(AccountError::new(
                400,
                "unsupported_login",
                format!(
                    "The account service at {center} did not advertise browser sign-in (authing_enabled and native_login_enabled must both be true). Use the service's API base, such as https://aitapp.cn/api."
                ),
            ));
        }
        let state_secret =
            state_secret().map_err(|message| AccountError::new(0, "random", message))?;
        let verifier = secret().map_err(|message| AccountError::new(0, "random", message))?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let (redirect, listener) = if mode.is_manual() {
            (landing_url(&center)?, None)
        } else {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|_| {
                AccountError::new(0, "callback", "Could not start the local sign-in callback.")
            })?;
            let redirect = format!(
                "http://{}/auth/callback",
                listener.local_addr().map_err(|_| AccountError::new(
                    0,
                    "callback",
                    "Could not read the local sign-in callback address.",
                ))?
            );
            (redirect, Some(listener))
        };
        let mut authorize = Url::parse(&format!("{center}/v1/auth/authorize")).map_err(|_| {
            AccountError::new(400, "invalid_center", "Invalid account service address.")
        })?;
        authorize
            .query_pairs_mut()
            .append_pair("redirect_uri", &redirect)
            .append_pair("state", &state_secret)
            .append_pair("code_challenge", &challenge);
        let url = authorize.to_string();
        state.send_modify(|snapshot| {
            snapshot.browser_url = Some(url.clone());
            snapshot.awaiting_callback = mode.is_manual();
            snapshot.callback_error = None;
        });
        super::save_login_url(&url);
        super::open_browser(&url);
        let code = if let Some(listener) = listener {
            timeout(
                Duration::from_secs(600),
                receive_code(listener, state_secret),
            )
            .await
            .map_err(|_| AccountError::new(408, "browser_timeout", "Browser sign-in expired."))?
            .map_err(|message| AccountError::new(400, "sign_in_failed", message))?
        } else {
            timeout(
                Duration::from_secs(600),
                receive_manual_code(&mut callback_rx, state_secret, state),
            )
            .await
            .map_err(|_| AccountError::new(408, "browser_timeout", "Browser sign-in expired."))?
            .map_err(|message| AccountError::new(400, "sign_in_failed", message))?
        };
        let data = request(
            &client,
            format!("{center}/v1/auth/client/exchange"),
            None,
            Method::POST,
            Some(json!({"code":code,"code_verifier":verifier})),
        )
        .await?;
        let token = data["access_token"]
            .as_str()
            .filter(|token| {
                !token.is_empty()
                    && token.len() <= 16384
                    && token.bytes().all(|byte| byte.is_ascii_graphic())
            })
            .ok_or_else(|| {
                AccountError::new(
                    502,
                    "invalid_login",
                    "The service returned an invalid login session.",
                )
            })?;
        let seconds = data["expires_in"]
            .as_u64()
            .filter(|seconds| *seconds > 0)
            .ok_or_else(|| {
                AccountError::new(
                    502,
                    "invalid_login",
                    "The service returned an invalid login session.",
                )
            })?;
        let expires = Instant::now()
            .checked_add(Duration::from_secs(seconds))
            .ok_or_else(|| {
                AccountError::new(
                    502,
                    "invalid_login",
                    "The service returned an invalid login session.",
                )
            })?;
        let display_name = ["display_name", "email", "phone_number"]
            .iter()
            .find_map(|key| {
                data["user"][key]
                    .as_str()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
            })
            .ok_or_else(|| {
                AccountError::new(
                    502,
                    "invalid_login",
                    "The service returned an invalid login session.",
                )
            })?
            .to_owned();
        let account_expires_at = data["user"]["expires_at"]
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        Ok(Self {
            center,
            installation,
            display_name,
            expires,
            account_expires_at,
            token: token.to_owned(),
            client,
            registration: uuid::Uuid::new_v4().to_string(),
            node_session: String::new(),
            node: String::new(),
            grant: None,
        })
    }

    /// Snapshot this access as a persistable session (30-day user JWT; the
    /// account service issues no refresh token for client exchange).
    pub(super) fn stored_session(&self) -> super::StoredSession {
        let remaining = self
            .expires
            .checked_duration_since(Instant::now())
            .unwrap_or_default();
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        super::StoredSession {
            center: self.center.clone(),
            token: self.token.clone(),
            expires_at_unix: now_unix + remaining.as_secs(),
            display_name: self.display_name.clone(),
            account_expires_at: self.account_expires_at.clone(),
            installation: self.installation.clone(),
            registration: self.registration.clone(),
        }
    }

    /// Rebuild an access from a persisted session without a browser round-trip.
    pub(super) fn from_stored(session: &super::StoredSession) -> Result<Self, AccountError> {
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let expired = || {
            AccountError::new(
                401,
                "unauthorized",
                "Your account session has expired. Sign in again.",
            )
        };
        if session.expires_at_unix <= now_unix
            || session.token.is_empty()
            || session.token.len() > 16384
            || !session.token.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(expired());
        }
        let center = normalize(&session.center)
            .map_err(|message| AccountError::new(400, "invalid_center", message))?;
        Ok(Self {
            center,
            display_name: session.display_name.clone(),
            expires: Instant::now()
                + Duration::from_secs(session.expires_at_unix - now_unix),
            account_expires_at: session.account_expires_at.clone(),
            client: client()?,
            token: session.token.clone(),
            installation: if session.installation.trim().is_empty() {
                uuid::Uuid::new_v4().to_string()
            } else {
                session.installation.clone()
            },
            registration: if uuid::Uuid::parse_str(&session.registration).is_ok() {
                session.registration.clone()
            } else {
                uuid::Uuid::new_v4().to_string()
            },
            node_session: String::new(),
            node: String::new(),
            grant: None,
        })
    }

    pub(super) async fn api(
        &self,
        path: &str,
        method: Method,
        body: Option<Value>,
    ) -> Result<Value, AccountError> {
        if self.expires <= Instant::now() {
            return Err(AccountError::new(
                401,
                "unauthorized",
                "Your account session has expired. Sign in again.",
            ));
        }
        request(
            &self.client,
            format!("{}{}", self.center, path),
            Some(&self.token),
            method,
            body,
        )
        .await
    }

    async fn register(&mut self) -> Result<(), AccountError> {
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(windows) {
            "win32"
        } else {
            std::env::consts::OS
        };
        let registered = self
            .api(
                "/v1/nodes/register",
                Method::POST,
                Some(json!({
                    "registration_id": self.registration,
                    "installation_id": self.installation,
                    "display_name": "Ait TUI",
                    "platform": platform,
                    "app_version": env!("CARGO_PKG_VERSION"),
                    "runtime": null,
                })),
            )
            .await?;
        self.node = valid_id(&registered["node_id"])?;
        self.node_session = valid_id(&registered["node_session_id"])?;
        if registered["hub_ep"] == "access" && registered["hub_ticket"].is_string() {
            self.grant = Some(ticket(&registered, true)?);
        }
        Ok(())
    }

    pub(super) async fn ticket(&mut self) -> Result<String, AccountError> {
        if self.node_session.is_empty() {
            self.register().await?;
        }
        if let Some(ticket) = self.grant.take() {
            return Ok(ticket);
        }
        let url = format!("/v1/node-sessions/{}/hub-tickets", self.node_session);
        match self
            .api(&url, Method::POST, Some(json!({"ep": "access"})))
            .await
        {
            Ok(grant) => ticket(&grant, false),
            Err(error) => {
                if matches!(
                    error.code.as_str(),
                    "node_session_expired" | "registration_expired"
                ) {
                    self.node_session.clear();
                    self.registration = uuid::Uuid::new_v4().to_string();
                }
                Err(error)
            }
        }
    }

    pub(super) async fn logout(&self) {
        if !self.node_session.is_empty() {
            let path = format!("/v1/node-sessions/{}", self.node_session);
            let _ = self.api(&path, Method::DELETE, None).await;
        }
    }
}

fn ticket(grant: &Value, on_register: bool) -> Result<String, AccountError> {
    if grant["hub_path"] != "/v1/hub" || (!on_register && grant["protocol"] != "ait-hub-v1") {
        return Err(AccountError::new(
            502,
            "invalid_hub",
            "Unsupported Ait Hub protocol.",
        ));
    }
    let features = grant["hub_features"]
        .as_array()
        .ok_or_else(|| AccountError::new(502, "invalid_hub", "Missing Hub capability list."))?;
    if !FEATURES
        .iter()
        .chain(std::iter::once(&"bulk"))
        .all(|feature| features.iter().any(|value| value == *feature))
    {
        return Err(AccountError::new(
            502,
            "invalid_hub",
            "The account service is missing required Ait Hub features.",
        ));
    }
    grant["hub_ticket"]
        .as_str()
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_owned)
        .ok_or_else(|| AccountError::new(502, "invalid_hub", "Malformed Ait Hub ticket."))
}
