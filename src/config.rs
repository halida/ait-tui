use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use clap::Parser;

pub const DEFAULT_LISTEN: &str = "127.0.0.1:7316";

#[derive(Debug, Parser, Clone)]
#[command(name = "ait-tui", version, about = "Ait terminal client MVP")]
pub struct Cli {
    /// Full WebSocket URL or host:port (overrides auto-discovery).
    #[arg(long)]
    pub url: Option<String>,
    /// Bearer token (overrides AIT_SERVER_TOKEN and local-api.token).
    #[arg(long)]
    pub token: Option<String>,
    /// Ait data directory containing local-api.token and config.toml.
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    /// Append protocol/debug logs to this file instead of stdout/stderr.
    #[arg(long)]
    pub log_file: Option<PathBuf>,
    /// Non-interactive connection probe against the daemon.
    #[arg(long)]
    pub probe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedConfig {
    pub url: String,
    pub token: Option<String>,
    pub data_dir: Option<PathBuf>,
}

pub fn resolve_config(cli: &Cli) -> Result<ResolvedConfig> {
    let home = dirs::home_dir().ok_or_else(|| anyhow!("cannot determine home directory"))?;
    let env_data_dir = cli.data_dir.clone().or_else(|| {
        env::var_os("AIT_DATA_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    });
    let data_dir = find_data_dir(env_data_dir.as_deref(), &home);

    let file_token = data_dir
        .as_deref()
        .and_then(|dir| read_trimmed_file(&dir.join("local-api.token")).ok());
    let env_token = env::var("AIT_SERVER_TOKEN").ok().filter(|s| !s.is_empty());
    let token = cli
        .token
        .clone()
        .filter(|s| !s.is_empty())
        .or(env_token)
        .or(file_token);

    let listen = data_dir
        .as_deref()
        .and_then(|dir| read_config_toml_listen(&dir.join("config.toml")))
        .unwrap_or_else(|| DEFAULT_LISTEN.to_owned());

    let url = match cli.url.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(value) => normalize_url(value),
        None => match env::var("AIT_SERVER_URL").ok().filter(|s| !s.is_empty()) {
            Some(value) => normalize_url(&value),
            None => listen_to_ws_url(&listen),
        },
    };

    Ok(ResolvedConfig {
        url,
        token,
        data_dir,
    })
}

/// Find the Ait data directory in priority order:
/// AIT_DATA_DIR/`--data-dir` -> ~/.ait -> ~/.ait-server-desktop -> ~/.ait-server.
/// Prefer the first directory containing `local-api.token`; otherwise first existing dir.
pub fn find_data_dir(env_dir: Option<&Path>, home: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = env_dir {
        candidates.push(dir.to_path_buf());
    }
    candidates.push(home.join(".ait"));
    candidates.push(home.join(".ait-server-desktop"));
    candidates.push(home.join(".ait-server"));

    for dir in &candidates {
        if dir.join("local-api.token").is_file() {
            return Some(dir.clone());
        }
    }
    candidates.into_iter().find(|dir| dir.is_dir())
}

pub fn read_trimmed_file(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    Ok(trim_line_endings(&text).to_owned())
}

pub fn trim_line_endings(text: &str) -> &str {
    text.trim_end_matches(['\r', '\n'])
}

/// Parse `listen` from config.toml, accepting either a top-level key or `[server].listen`.
pub fn read_config_toml_listen(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    parse_config_toml_listen(&text)
}

pub fn parse_config_toml_listen(text: &str) -> Option<String> {
    let value: toml::Value = toml::from_str(text).ok()?;
    let listen = value
        .get("listen")
        .or_else(|| value.get("server").and_then(|server| server.get("listen")))
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(listen.to_owned())
}

pub fn listen_to_ws_url(listen: &str) -> String {
    normalize_url(listen)
}

pub fn normalize_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        if trimmed.ends_with("/v1/ws") {
            return trimmed.to_owned();
        }
        return format!("{}/v1/ws", trimmed.trim_end_matches('/'));
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host = rest.trim_end_matches('/');
        return format!("ws://{host}/v1/ws");
    }
    if let Some(rest) = trimmed.strip_prefix("https://") {
        let host = rest.trim_end_matches('/');
        return format!("wss://{host}/v1/ws");
    }
    let host = trimmed.trim_end_matches('/');
    if host.contains("/v1/ws") {
        format!("ws://{host}")
    } else {
        format!("ws://{host}/v1/ws")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_home(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("ait-tui-config-{name}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn data_dir_prefers_first_directory_with_token() {
        let home = temp_home("order");
        fs::create_dir_all(home.join(".ait")).unwrap();
        fs::create_dir_all(home.join(".ait-server-desktop")).unwrap();
        fs::write(
            home.join(".ait-server-desktop/local-api.token"),
            "desktop-token\n",
        )
        .unwrap();
        assert_eq!(
            find_data_dir(None, &home),
            Some(home.join(".ait-server-desktop"))
        );
    }

    #[test]
    fn data_dir_honors_env_dir_first_even_if_later_home_has_token() {
        let home = temp_home("env");
        let env_dir = temp_home("explicit");
        fs::create_dir_all(home.join(".ait")).unwrap();
        fs::write(home.join(".ait/local-api.token"), "home-token").unwrap();
        fs::write(env_dir.join("local-api.token"), "env-token").unwrap();
        assert_eq!(find_data_dir(Some(&env_dir), &home), Some(env_dir));
    }

    #[test]
    fn data_dir_falls_back_to_ait_then_existing_dir() {
        let home = temp_home("fallback");
        fs::create_dir_all(home.join(".ait")).unwrap();
        fs::create_dir_all(home.join(".ait-server")).unwrap();
        fs::write(home.join(".ait-server/local-api.token"), "server-token").unwrap();
        // ~/.ait exists but has no token, so ~/.ait-server with token wins.
        assert_eq!(find_data_dir(None, &home), Some(home.join(".ait-server")));
        let home2 = temp_home("existing");
        fs::create_dir_all(home2.join(".ait-server-desktop")).unwrap();
        assert_eq!(
            find_data_dir(None, &home2),
            Some(home2.join(".ait-server-desktop"))
        );
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&home2);
    }

    #[test]
    fn token_reader_trims_crlf_only() {
        let dir = temp_home("token");
        let path = dir.join("local-api.token");
        fs::write(&path, "  secret-token \r\n").unwrap();
        assert_eq!(read_trimmed_file(&path).unwrap(), "  secret-token ");
        assert_eq!(trim_line_endings("abc\r\n\n"), "abc");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_toml_listen_forms() {
        assert_eq!(
            parse_config_toml_listen("listen = \"127.0.0.1:9001\"\n"),
            Some("127.0.0.1:9001".to_owned())
        );
        assert_eq!(
            parse_config_toml_listen("[server]\nlisten = \"0.0.0.0:7316\"\n"),
            Some("0.0.0.0:7316".to_owned())
        );
        assert_eq!(parse_config_toml_listen("other = 1\n"), None);
        assert_eq!(parse_config_toml_listen("not toml = ["), None);
    }

    #[test]
    fn url_normalization() {
        assert_eq!(
            listen_to_ws_url("127.0.0.1:7316"),
            "ws://127.0.0.1:7316/v1/ws"
        );
        assert_eq!(
            normalize_url("ws://127.0.0.1:7316/v1/ws"),
            "ws://127.0.0.1:7316/v1/ws"
        );
        assert_eq!(
            normalize_url("ws://127.0.0.1:7316"),
            "ws://127.0.0.1:7316/v1/ws"
        );
        assert_eq!(normalize_url("http://host:1234/"), "ws://host:1234/v1/ws");
    }
}
