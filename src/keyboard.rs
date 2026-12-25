//! Terminal keyboard enhancement negotiation.
//!
//! Composer Insert uses Alt+Enter as the default newline binding. It needs
//! no terminal or tmux configuration: legacy terminals and tmux with
//! `extended-keys off` send `ESC CR` (`1b 0d`), which crossterm parses as
//! Enter+ALT, while terminals honoring the Kitty protocol send `CSI 13;3u`.
//! Shift+Enter remains supported opportunistically when the terminal and
//! multiplexer both forward CSI-u (`CSI 13;2u`), but is not relied upon.
//!
//! Kitty/foot/WezTerm/Alacritty/Ghostty understand the Kitty keyboard
//! protocol push (`CSI > 1 u`), which makes modified Enter/BackTab/etc.
//! unambiguous. tmux does not speak that push; instead panes must request
//! xterm modifyOtherKeys mode 2 (`CSI > 4 ; 2 m`) and tmux has to report keys
//! in CSI-u form (`set -s extended-keys on`/`always` and
//! `set -s extended-keys-format csi-u`). crossterm 0.28 only parses CSI-u,
//! not tmux's legacy `CSI 27;mod;code~` xterm form, so modifyOtherKeys is
//! requested only when tmux is configured to emit CSI-u. Everything else
//! keeps the existing Kitty request; Alt+Enter still works there.

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) const COMPOSER_NEWLINE_HINT: &str = "发送（补全时应用）/ 换行（Alt+Enter）";
const TMUX_COMMAND_TIMEOUT: Duration = Duration::from_millis(300);

const KITTY_ENABLE: &str = "\x1b[>1u";
const KITTY_DISABLE: &str = "\x1b[<1u";
const MODIFY_OTHER_KEYS_ENABLE: &str = "\x1b[>4;2m";
const MODIFY_OTHER_KEYS_DISABLE: &str = "\x1b[>4;0m";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyboardProtocol {
    request_modify_other_keys: bool,
}

impl KeyboardProtocol {
    pub fn new(request_modify_other_keys: bool) -> Self {
        Self {
            request_modify_other_keys,
        }
    }

    #[cfg(test)]
    pub fn requests_modify_other_keys(self) -> bool {
        self.request_modify_other_keys
    }

    pub fn write_enable(self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(KITTY_ENABLE.as_bytes())?;
        if self.request_modify_other_keys {
            out.write_all(MODIFY_OTHER_KEYS_ENABLE.as_bytes())?;
        }
        out.flush()
    }

    pub fn write_disable(self, out: &mut impl Write) -> io::Result<()> {
        if self.request_modify_other_keys {
            out.write_all(MODIFY_OTHER_KEYS_DISABLE.as_bytes())?;
        }
        out.write_all(KITTY_DISABLE.as_bytes())?;
        out.flush()
    }
}

/// tmux only forwards modified keys in CSI-u form when extended keys are
/// active and the server format is `csi-u`.
pub fn parse_tmux_keyboard_support(server_options: &str) -> bool {
    let mut extended_keys = None;
    let mut format = None;
    for line in server_options.lines() {
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("extended-keys") => extended_keys = fields.next(),
            Some("extended-keys-format") => format = fields.next(),
            _ => {}
        }
    }
    matches!(extended_keys, Some("on" | "always"))
        && format.is_some_and(|value| value.eq_ignore_ascii_case("csi-u"))
}

pub fn from_tmux_options(tmux_active: bool, server_options: Option<&str>) -> KeyboardProtocol {
    KeyboardProtocol::new(tmux_active && server_options.is_some_and(parse_tmux_keyboard_support))
}

pub fn detect() -> KeyboardProtocol {
    if !in_tmux() {
        return KeyboardProtocol::default();
    }
    let options = tmux_server_options();
    from_tmux_options(true, options.as_deref())
}

fn in_tmux() -> bool {
    std::env::var("TMUX").is_ok_and(|value| !value.trim().is_empty())
}

fn tmux_server_options() -> Option<String> {
    let mut child = Command::new("tmux")
        .args(["show-options", "-s"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut options = String::new();
                child.stdout.take()?.read_to_string(&mut options).ok()?;
                return Some(options);
            }
            Ok(None) => {
                if started.elapsed() >= TMUX_COMMAND_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests;
