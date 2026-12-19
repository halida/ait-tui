//! Online account sign-in and the minimal Hub link that lists the account's hosts.
mod auth;
mod hub;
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
}

#[derive(Clone)]
pub struct Account {
    state: watch::Receiver<Snapshot>,
    cancel: watch::Sender<bool>,
    callback: mpsc::Sender<String>,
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
            let mut access = tokio::select! {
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
                    state_tx.send_modify(|snapshot| {
                        snapshot.phase = Phase::Failed(
                            "Your account session expired. Sign in again.".to_owned(),
                        );
                        snapshot.hosts.clear();
                        snapshot.browser_url = None;
                    });
                    return;
                }
                _ = hub::run(&mut access, &state_tx) => {}
            }
            let _ = timeout(Duration::from_secs(4), access.logout()).await;
        });
        Self {
            state: state_rx,
            cancel: cancel_tx,
            callback: callback_tx,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.borrow().clone()
    }

    pub fn logout(&self) {
        self.cancel.send_replace(true);
    }

    pub fn submit_callback(&self, input: &str) {
        let _ = self.callback.try_send(input.to_owned());
    }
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
