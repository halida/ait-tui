//! Clipboard delivery for the TUI.
//!
//! Terminals are inconsistent about OSC 52 (and tmux' `set-clipboard
//! external` silently drops application OSC 52 sequences), so writes try, in
//! order: verified local clipboard tools, tmux's own clipboard forwarding
//! (`load-buffer -w`, which works regardless of `set-clipboard`), and finally
//! a direct OSC 52 sequence. Failures are reported so the UI can show an
//! actionable status hint instead of claiming success.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

const COMMAND_TIMEOUT: Duration = Duration::from_millis(500);
const TMUX_BUFFER_NAME: &str = "ait-tui-clip";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMethod {
    WlCopy,
    Xclip,
    Xsel,
    Pbcopy,
    Tmux,
    Osc52,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyResult {
    pub method: Option<CopyMethod>,
    pub error: Option<String>,
}

impl CopyResult {
    fn succeeded(method: CopyMethod) -> Self {
        Self {
            method: Some(method),
            error: None,
        }
    }

    fn failed(error: impl Into<String>) -> Self {
        Self {
            method: None,
            error: Some(error.into()),
        }
    }

    pub fn is_ok(&self) -> bool {
        self.method.is_some()
    }
}

/// Host operations used by clipboard delivery. Injectable so tests can verify
/// fallback order and failure handling without touching the real clipboard.
pub trait ClipboardHost {
    fn env(&self, key: &str) -> Option<String>;
    /// Resolve `(WAYLAND_DISPLAY, XDG_RUNTIME_DIR)` from the environment or a
    /// local Wayland socket when tmux/SSH stripped the variables.
    fn wayland_env(&self) -> Option<(String, String)>;
    fn is_macos(&self) -> bool;
    fn tmux_active(&self) -> bool {
        self.env("TMUX")
            .is_some_and(|value| !value.trim().is_empty())
    }
    fn run(
        &mut self,
        program: &str,
        args: &[&str],
        envs: &[(&str, &str)],
        input: &str,
    ) -> Result<(), String>;
    fn write_terminal(&mut self, bytes: &[u8]) -> std::io::Result<()>;
}

pub struct SystemClipboard {
    timeout: Duration,
}

impl Default for SystemClipboard {
    fn default() -> Self {
        Self {
            timeout: COMMAND_TIMEOUT,
        }
    }
}

impl SystemClipboard {
    #[cfg(test)]
    fn with_timeout(timeout: Duration) -> Self {
        Self { timeout }
    }
}

impl ClipboardHost for SystemClipboard {
    fn env(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    fn wayland_env(&self) -> Option<(String, String)> {
        let runtime_dir = self
            .env("XDG_RUNTIME_DIR")
            .filter(|value| !value.trim().is_empty())
            .or_else(|| dirs::runtime_dir().map(|dir| dir.to_string_lossy().into_owned()));
        if let Some(display) = self
            .env("WAYLAND_DISPLAY")
            .filter(|value| !value.trim().is_empty())
        {
            return Some((display, runtime_dir.unwrap_or_default()));
        }
        let runtime_dir = runtime_dir?;
        let display = discover_wayland_display(Path::new(&runtime_dir))?;
        Some((display, runtime_dir))
    }

    fn is_macos(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn run(
        &mut self,
        program: &str,
        args: &[&str],
        envs: &[(&str, &str)],
        input: &str,
    ) -> Result<(), String> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (key, value) in envs {
            command.env(key, value);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let data = input.to_owned();
            thread::spawn(move || {
                let _ = stdin.write_all(data.as_bytes());
            });
        }
        let deadline = Instant::now() + self.timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("{program}: 超时"));
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program}: {error}"));
                }
            }
        };
        if status.success() {
            Ok(())
        } else {
            let code = status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "signal".to_owned());
            Err(format!("{program}: 退出码 {code}"))
        }
    }

    fn write_terminal(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let mut stdout = std::io::stdout();
        stdout.write_all(bytes)?;
        stdout.flush()
    }
}

fn discover_wayland_display(runtime_dir: &Path) -> Option<String> {
    use std::os::unix::fs::FileTypeExt;

    let mut sockets = Vec::new();
    for entry in std::fs::read_dir(runtime_dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("wayland-") || name.ends_with(".lock") {
            continue;
        }
        if std::fs::metadata(entry.path())
            .map(|meta| meta.file_type().is_socket())
            .unwrap_or(false)
        {
            sockets.push(name);
        }
    }
    sockets.sort_by_key(|name| {
        name.strip_prefix("wayland-")
            .and_then(|suffix| suffix.parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    });
    sockets.into_iter().next()
}

pub fn osc52_sequence(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", BASE64.encode(text))
}

pub fn in_tmux() -> bool {
    std::env::var("TMUX").is_ok_and(|value| !value.trim().is_empty())
}

pub fn failure_message(result: &CopyResult, in_tmux: bool) -> String {
    let detail = result.error.as_deref().unwrap_or("未知错误");
    if in_tmux {
        format!(
            "复制失败：{detail}；请在 tmux 执行 set -g set-clipboard on，或安装 wl-copy/xclip 后重试"
        )
    } else {
        format!("复制失败：{detail}；请确认终端支持 OSC 52，或安装 wl-copy/xclip/xsel 后重试")
    }
}

pub fn copy_text(text: &str) -> CopyResult {
    let mut host = SystemClipboard::default();
    copy_with(text, &mut host)
}

fn attempt<H: ClipboardHost + ?Sized>(
    host: &mut H,
    text: &str,
    method: CopyMethod,
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    errors: &mut Vec<String>,
) -> Option<CopyResult> {
    match host.run(program, args, envs, text) {
        Ok(()) => Some(CopyResult::succeeded(method)),
        Err(error) => {
            errors.push(error);
            None
        }
    }
}

pub fn copy_with<H: ClipboardHost + ?Sized>(text: &str, host: &mut H) -> CopyResult {
    if text.is_empty() {
        return CopyResult::failed("没有可复制的内容");
    }
    let mut errors: Vec<String> = Vec::new();

    if host.is_macos()
        && let Some(result) = attempt(
            host,
            text,
            CopyMethod::Pbcopy,
            "pbcopy",
            &[],
            &[],
            &mut errors,
        )
    {
        return result;
    }

    if let Some((display, runtime_dir)) = host.wayland_env() {
        let mut envs = vec![("WAYLAND_DISPLAY", display.as_str())];
        if !runtime_dir.is_empty() {
            envs.push(("XDG_RUNTIME_DIR", runtime_dir.as_str()));
        }
        if let Some(result) = attempt(
            host,
            text,
            CopyMethod::WlCopy,
            "wl-copy",
            &[],
            &envs,
            &mut errors,
        ) {
            return result;
        }
    }

    if host
        .env("DISPLAY")
        .is_some_and(|display| !display.trim().is_empty())
    {
        if let Some(result) = attempt(
            host,
            text,
            CopyMethod::Xclip,
            "xclip",
            &["-selection", "clipboard", "-in"],
            &[],
            &mut errors,
        ) {
            return result;
        }
        if let Some(result) = attempt(
            host,
            text,
            CopyMethod::Xsel,
            "xsel",
            &["--clipboard", "--input"],
            &[],
            &mut errors,
        ) {
            return result;
        }
    }

    if host.tmux_active()
        && let Some(result) = attempt(
            host,
            text,
            CopyMethod::Tmux,
            "tmux",
            &["load-buffer", "-w", "-b", TMUX_BUFFER_NAME, "-"],
            &[],
            &mut errors,
        )
    {
        let _ = host.run("tmux", &["delete-buffer", "-b", TMUX_BUFFER_NAME], &[], "");
        return result;
    }

    let sequence = osc52_sequence(text);
    match host.write_terminal(sequence.as_bytes()) {
        Ok(()) => CopyResult::succeeded(CopyMethod::Osc52),
        Err(error) => {
            errors.push(format!("OSC 52: {error}"));
            let detail = if errors.is_empty() {
                "未找到可用的剪贴板工具".to_owned()
            } else {
                errors.join("; ")
            };
            CopyResult::failed(detail)
        }
    }
}

#[cfg(test)]
mod tests;
