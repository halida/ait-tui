//! Online account sign-in and the minimal Hub link that lists the account's hosts.
mod auth;
pub(crate) mod hub;
#[cfg(test)]
mod tests;

pub use auth::normalize;
pub use auth::{DEFAULT_CENTER, GLOBAL_CENTER};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

pub const FEATURES: [&str; 5] = ["lease", "hosts", "state", "credit", "download"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Auto,
    Cn,
    Global,
    Custom(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginMode {
    Local,
    Manual,
}

impl LoginMode {
    pub fn is_manual(self) -> bool {
        matches!(self, Self::Manual)
    }
}

/// Prefer a loopback callback on a local desktop; use a manual paste callback over SSH/headless tmux.
pub fn prefer_manual_login() -> bool {
    match std::env::var("AIT_TUI_LOGIN_MODE").ok().as_deref() {
        Some("manual" | "remote") => return true,
        Some("local" | "loopback") => return false,
        _ => {}
    }
    if ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .any(|key| std::env::var_os(key).is_some())
    {
        return true;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let has_display = ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|key| std::env::var_os(key).is_some());
        if !has_display {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl AccountError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_owned(),
            message: message.into(),
        }
    }
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AccountError {}

pub(super) fn valid_id(value: &Value) -> Result<String, AccountError> {
    let id = value
        .as_str()
        .ok_or_else(|| AccountError::new(502, "invalid_hub", "Missing service identifier."))?;
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(AccountError::new(
            502,
            "invalid_hub",
            "Invalid identifier from account service.",
        ));
    }
    Ok(id.to_owned())
}

#[derive(Clone, Debug, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Host {
    pub host_id: String,
    pub name: String,
    pub platform: Option<String>,
    pub node_id: Option<String>,
    pub server_id: Option<String>,
    pub instance_id: Option<String>,
    pub app_version: Option<String>,
    pub state: String,
    #[serde(rename = "f")]
    pub features: Vec<String>,
}

impl Host {
    pub fn online(&self) -> bool {
        self.state == "online"
            && [&self.node_id, &self.server_id, &self.instance_id]
                .into_iter()
                .all(|id| id.as_ref().is_some_and(|value| !value.is_empty()))
    }

    pub fn label(&self) -> String {
        if self.name.trim().is_empty() {
            "Ait host".to_owned()
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    SignedOut,
    SigningIn,
    Connecting,
    Online,
    Retrying(String),
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub center: String,
    pub name: String,
    pub phase: Phase,
    pub hosts: Vec<Host>,
    pub browser_url: Option<String>,
    pub account_expires_at: Option<String>,
    pub manual_callback: bool,
    pub awaiting_callback: bool,
    pub callback_error: Option<String>,
    /// This client's own Hub node id, once registered; the hosts list
    /// includes our own host, which remote-session callers must skip.
    pub own_node: Option<String>,
}

#[derive(Clone)]
pub struct Account {
    state: watch::Receiver<Snapshot>,
    cancel: watch::Sender<bool>,
    callback: mpsc::Sender<String>,
    hub: std::sync::Arc<hub::HubInner>,
}

impl Account {
    pub fn login(entry: Entry, installation: String, mode: LoginMode) -> Self {
        let (state_tx, state_rx) = watch::channel(Snapshot {
            phase: Phase::SigningIn,
            manual_callback: mode.is_manual(),
            ..Default::default()
        });
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let (callback_tx, callback_rx) = mpsc::channel(8);
        let hub_inner = std::sync::Arc::new(hub::HubInner::new());
        let hub_inner_task = hub_inner.clone();
        tokio::spawn(async move {
            let center = tokio::select! {
                _ = cancelled(&mut cancel_rx) => return,
                result = resolve_center(&entry) => match result {
                    Ok(center) => center,
                    Err(error) => {
                        state_tx.send_modify(|snapshot| {
                            snapshot.phase = Phase::Failed(error.message);
                            snapshot.browser_url = None;
                            snapshot.awaiting_callback = false;
                        });
                        return;
                    }
                },
            };
            state_tx.send_modify(|snapshot| {
                snapshot.center = center.clone();
                snapshot.phase = Phase::SigningIn;
                snapshot.browser_url = None;
                snapshot.manual_callback = mode.is_manual();
                snapshot.awaiting_callback = false;
                snapshot.callback_error = None;
            });
            let access = tokio::select! {
                _ = cancelled(&mut cancel_rx) => {
                    state_tx.send_modify(|snapshot| snapshot.phase = Phase::SignedOut);
                    return;
                }
                result = auth::Access::login(center, installation, mode, callback_rx, &state_tx) => match result {
                    Ok(access) => access,
                    Err(error) => {
                        state_tx.send_modify(|snapshot| {
                            snapshot.phase = Phase::Failed(error.message);
                            snapshot.browser_url = None;
                            snapshot.awaiting_callback = false;
                            snapshot.callback_error = None;
                        });
                        return;
                    }
                },
            };
            save_stored_session(&access.stored_session());
            drive_connected(access, state_tx, cancel_rx, hub_inner_task).await;
        });
        Self {
            state: state_rx,
            cancel: cancel_tx,
            callback: callback_tx,
            hub: hub_inner,
        }
    }

    /// Resume a previously persisted session (see `StoredSession`) without
    /// going through the browser again — this is what keeps the user signed
    /// in after the TUI exits and re-enters.
    pub fn resume(session: StoredSession) -> Self {
        let (state_tx, state_rx) = watch::channel(Snapshot {
            phase: Phase::Connecting,
            center: session.center.clone(),
            name: session.display_name.clone(),
            account_expires_at: session.account_expires_at.clone(),
            ..Default::default()
        });
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (callback_tx, _callback_rx) = mpsc::channel(8);
        let hub_inner = std::sync::Arc::new(hub::HubInner::new());
        let hub_inner_task = hub_inner.clone();
        tokio::spawn(async move {
            match auth::Access::from_stored(&session) {
                Ok(access) => {
                    drive_connected(access, state_tx, cancel_rx, hub_inner_task).await
                }
                Err(error) => {
                    clear_stored_session();
                    state_tx.send_modify(|snapshot| {
                        snapshot.phase = Phase::Failed(error.message);
                        snapshot.browser_url = None;
                    });
                }
            }
        });
        Self {
            state: state_rx,
            cancel: cancel_tx,
            callback: callback_tx,
            hub: hub_inner,
        }
    }

    /// Open an `rpc` Hub session to a sibling node, carrying `hello` as the
    /// open payload (the daemon business hello). The returned handle sends
    /// business payloads; events arrive on the receiver: first `Accepted`
    /// with the peer's server_info payload, then `Message`s, finally `Closed`.
    pub async fn open_rpc(
        &self,
        target_node: &str,
        hello: Vec<u8>,
    ) -> Result<(hub::HubSessionHandle, mpsc::Receiver<hub::HubSessionEvent>), String> {
        self.hub.open(target_node, hello).await
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.borrow().clone()
    }

    /// Subscribe to snapshot changes for event-driven UI synchronization.
    pub fn subscribe(&self) -> watch::Receiver<Snapshot> {
        self.state.clone()
    }

    pub fn logout(&self) {
        // Explicit sign-out forgets the persisted session synchronously, so a
        // replaced login that is still in flight cannot race the old task's
        // cancellation path into deleting the new session later.
        clear_stored_session();
        clear_login_url();
        self.cancel.send_replace(true);
    }

    pub fn submit_callback(&self, input: &str) {
        let _ = self.callback.try_send(input.to_owned());
    }
}

/// Shared tail of browser login and session resume: publish the connected
/// snapshot, run the Hub link until cancellation, token expiry, or Hub
/// shutdown, then drop the node session.
async fn drive_connected(
    mut access: auth::Access,
    state_tx: watch::Sender<Snapshot>,
    mut cancel_rx: watch::Receiver<bool>,
    hub_inner: std::sync::Arc<hub::HubInner>,
) {
    state_tx.send_modify(|snapshot| {
        snapshot.name = access.display_name.clone();
        snapshot.center = access.center.clone();
        snapshot.account_expires_at = access.account_expires_at.clone();
        snapshot.phase = Phase::Connecting;
        snapshot.browser_url = None;
        snapshot.awaiting_callback = false;
        snapshot.callback_error = None;
    });
    tokio::select! {
        _ = cancelled(&mut cancel_rx) => {
            state_tx.send_modify(|snapshot| {
                snapshot.phase = Phase::SignedOut;
                snapshot.hosts.clear();
                snapshot.browser_url = None;
            });
        }
        _ = tokio::time::sleep(access.expires.saturating_duration_since(Instant::now())) => {
            clear_stored_session();
            state_tx.send_modify(|snapshot| {
                snapshot.phase = Phase::Failed(
                    "Your account session expired. Sign in again.".to_owned(),
                );
                snapshot.hosts.clear();
                snapshot.browser_url = None;
            });
            return;
        }
        _ = hub::run(&mut access, &state_tx, &hub_inner) => {}
    }
    let _ = timeout(Duration::from_secs(4), access.logout()).await;
}

async fn cancelled(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn resolve_center(entry: &Entry) -> Result<String, AccountError> {
    match entry {
        Entry::Cn => Ok(DEFAULT_CENTER.to_owned()),
        Entry::Global => Ok(GLOBAL_CENTER.to_owned()),
        Entry::Custom(url) => {
            let center = normalize(url)
                .map_err(|message| AccountError::new(400, "invalid_center", message))?;
            let parsed = url::Url::parse(&center).map_err(|_| {
                AccountError::new(400, "invalid_center", "Invalid account service address.")
            })?;
            if matches!(parsed.path(), "" | "/") {
                let base = center.trim_end_matches('/');
                let with_api = format!("{base}/api");
                let client = auth::client()?;
                match auth::login_methods(&client, &with_api).await {
                    Ok(true) => return Ok(with_api),
                    Ok(false) => {
                        if auth::login_methods(&client, &center).await == Ok(true) {
                            return Ok(center);
                        }
                        return Ok(with_api);
                    }
                    Err(error) if error.status == 404 => return Ok(center),
                    Err(error) => return Err(error),
                }
            }
            Ok(center)
        }
        Entry::Auto => {
            let client = auth::client()?;
            let region = recommend_region(&client).await.unwrap_or_default();
            let preferred = if region == "global" {
                GLOBAL_CENTER
            } else {
                DEFAULT_CENTER
            };
            let fallback = if preferred == DEFAULT_CENTER {
                GLOBAL_CENTER
            } else {
                DEFAULT_CENTER
            };
            for center in [preferred, fallback] {
                if auth::login_methods(&client, center).await == Ok(true) {
                    return Ok(center.to_owned());
                }
            }
            Err(AccountError::new(
                0,
                "unreachable",
                "Could not reach the official Ait sign-in service. Try again or choose a service entry.",
            ))
        }
    }
}

async fn recommend_region(client: &reqwest::Client) -> Option<String> {
    async fn bootstrap(client: &reqwest::Client, center: &str) -> Option<String> {
        let result = timeout(
            Duration::from_millis(1500),
            auth::request(
                client,
                format!("{center}/v1/client/bootstrap"),
                None,
                reqwest::Method::GET,
                None,
            ),
        )
        .await
        .ok()?
        .ok()?;
        let region = result["recommended_region"].as_str()?;
        matches!(region, "cn" | "global").then(|| region.to_owned())
    }
    let (cn, global) = tokio::join!(
        bootstrap(client, DEFAULT_CENTER),
        bootstrap(client, GLOBAL_CENTER)
    );
    cn.or(global)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SavedEntry {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub center: Option<String>,
}

fn online_config_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|dir| dir.join("ait-tui").join("online.json"))
}

pub fn load_saved_entry() -> SavedEntry {
    let Some(path) = online_config_path() else {
        return SavedEntry::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_saved_entry(mode: &str, center: Option<&str>) {
    let Some(path) = online_config_path() else {
        return;
    };
    let saved = SavedEntry {
        mode: mode.to_owned(),
        center: center.map(str::to_owned),
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(&saved) {
        let _ = std::fs::write(&path, text);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

/// A signed-in account session persisted across restarts. The account
/// service's client exchange returns a single long-lived user JWT (30 days,
/// no refresh token), so remembering it is what keeps the user signed in
/// after the TUI exits and re-enters.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredSession {
    pub center: String,
    pub token: String,
    pub expires_at_unix: u64,
    pub display_name: String,
    #[serde(default)]
    pub account_expires_at: Option<String>,
    #[serde(default)]
    pub installation: String,
    #[serde(default)]
    pub registration: String,
}

impl StoredSession {
    fn is_valid_at(&self, now_unix: u64) -> bool {
        self.expires_at_unix > now_unix
            && !self.token.is_empty()
            && self.token.len() <= 16384
            && self.token.bytes().all(|byte| byte.is_ascii_graphic())
            && !self.display_name.trim().is_empty()
            && normalize(&self.center).is_ok()
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn online_session_path() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("AIT_TUI_ONLINE_SESSION_PATH")
        && !path.is_empty()
    {
        return Some(path.into());
    }
    dirs::config_dir().map(|dir| dir.join("ait-tui").join("online-session.json"))
}

fn save_stored_session_at(path: &std::path::Path, session: &StoredSession) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(session)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(text.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn load_stored_session_at(path: &std::path::Path, now_unix: u64) -> Option<StoredSession> {
    let text = std::fs::read_to_string(path).ok()?;
    let session: StoredSession = serde_json::from_str(&text).ok()?;
    session.is_valid_at(now_unix).then_some(session)
}

/// Load the persisted session for auto-resume at startup. Expired or invalid
/// files are discarded. No-op under `cfg(test)` so tests never touch the
/// developer's real session file (or get resumed by a stale one).
pub fn load_stored_session() -> Option<StoredSession> {
    #[cfg(test)]
    {
        return None;
    }
    #[allow(unreachable_code)]
    {
        let path = online_session_path()?;
        let session = load_stored_session_at(&path, now_unix());
        if session.is_none() {
            let _ = std::fs::remove_file(&path);
        }
        session
    }
}

pub fn save_stored_session(session: &StoredSession) {
    #[cfg(test)]
    {
        let _ = session;
        return;
    }
    #[allow(unreachable_code)]
    if let Some(path) = online_session_path() {
        let _ = save_stored_session_at(&path, session);
    }
}

pub fn clear_stored_session() {
    #[cfg(test)]
    {
        return;
    }
    #[allow(unreachable_code)]
    if let Some(path) = online_session_path() {
        let _ = std::fs::remove_file(path);
    }
}

fn online_login_url_path() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("AIT_TUI_LOGIN_URL_PATH")
        && !path.is_empty()
    {
        return Some(path.into());
    }
    dirs::config_dir().map(|dir| dir.join("ait-tui").join("login-url.txt"))
}

fn save_login_url_at(path: &std::path::Path, url: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(url.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Persist the current sign-in URL so it can be retrieved intact even when
/// the terminal/tmux/SSH clipboard path (OSC 52) truncates the long URL:
/// from a local terminal, `ssh <host> 'cat ~/.config/ait-tui/login-url.txt' | pbcopy`.
/// No-op under `cfg(test)`, mirroring `save_stored_session`.
pub fn save_login_url(url: &str) {
    #[cfg(test)]
    {
        let _ = url;
        return;
    }
    #[allow(unreachable_code)]
    if let Some(path) = online_login_url_path() {
        let _ = save_login_url_at(&path, url);
    }
}

pub fn clear_login_url() {
    #[cfg(test)]
    {
        return;
    }
    #[allow(unreachable_code)]
    if let Some(path) = online_login_url_path() {
        let _ = std::fs::remove_file(path);
    }
}

pub fn installation_id() -> String {
    let path = dirs::config_dir().map(|dir| dir.join("ait-tui").join("installation"));
    if let Some(path) = &path
        && let Ok(value) = std::fs::read_to_string(path)
    {
        let value = value.trim();
        if uuid::Uuid::parse_str(value).is_ok() {
            return value.to_owned();
        }
    }
    let generated = uuid::Uuid::new_v4().to_string();
    if let Some(path) = &path {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, &generated);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    generated
}

pub(crate) fn open_browser(url: &str) {
    #[cfg(test)]
    let _ = url;
    #[cfg(not(test))]
    {
        #[cfg(target_os = "macos")]
        let result = std::process::Command::new("open").arg(url).spawn();
        #[cfg(target_os = "windows")]
        let result = std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(url)
            .spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let result = std::process::Command::new("xdg-open").arg(url).spawn();
        let _ = result;
    }
}
