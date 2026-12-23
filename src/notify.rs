//! Terminal-native notification encoding for the optional Settings feature.
//!
//! All encoders are pure string builders so they can be unit-tested without a
//! terminal. User-controlled titles/bodies are sanitized before being embedded
//! in OSC payloads to prevent escape-sequence injection.

pub const TMUX_PASSTHROUGH_HINT: &str =
    "tmux 下 OSC 通知需启用 `set -g allow-passthrough on`；BEL 始终可用";

pub const MAX_TITLE_CHARS: usize = 80;
pub const MAX_BODY_CHARS: usize = 240;

/// Terminal notification protocol selected in Settings → 通知.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotifyMethod {
    /// BEL (`\x07`): works in every terminal and through ssh/tmux.
    #[default]
    Bell,
    /// OSC 9: Ghostty / iTerm2 / WezTerm / Foot.
    Osc9,
    /// OSC 777: rxvt / VTE / Kitty.
    Osc777,
    /// BEL + OSC 9 combined.
    Both,
}

impl NotifyMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bell => "bell",
            Self::Osc9 => "osc9",
            Self::Osc777 => "osc777",
            Self::Both => "both",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Bell => "终端铃声 (bell)",
            Self::Osc9 => "OSC 9 弹窗 (osc9)",
            Self::Osc777 => "OSC 777 (osc777)",
            Self::Both => "铃声 + OSC 9 (both)",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "bell" => Some(Self::Bell),
            "osc9" => Some(Self::Osc9),
            "osc777" => Some(Self::Osc777),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    /// Parse persisted settings, falling back to the safest protocol (`bell`).
    pub fn from_config(raw: &str) -> Self {
        Self::parse(raw).unwrap_or_default()
    }

    pub const fn all() -> [Self; 4] {
        [Self::Bell, Self::Osc9, Self::Osc777, Self::Both]
    }
}

/// Normalize user text: drop ESC/BEL/C0/C1 controls, collapse whitespace and
/// bound length. Optionally replace `;` so OSC 777 fields cannot break out of
/// their positional grammar.
pub fn sanitize_notification_text(raw: &str, max_chars: usize, protect_semicolon: bool) -> String {
    let mut cleaned = String::new();
    let mut last_was_space = true;
    for ch in raw.chars() {
        let mapped = if ch.is_control() {
            ' '
        } else if protect_semicolon && ch == ';' {
            '；'
        } else {
            ch
        };
        if mapped.is_whitespace() {
            if !last_was_space {
                cleaned.push(' ');
                last_was_space = true;
            }
        } else {
            cleaned.push(mapped);
            last_was_space = false;
        }
    }
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut truncated: String = trimmed.chars().take(keep).collect();
    truncated.push('…');
    truncated
}

pub fn encode_bell() -> &'static str {
    "\x07"
}

fn osc9_text(title: &str, body: &str) -> String {
    let title = sanitize_notification_text(title, MAX_TITLE_CHARS, false);
    let body = sanitize_notification_text(body, MAX_BODY_CHARS, false);
    match (title.is_empty(), body.is_empty()) {
        (false, false) => format!("{title}: {body}"),
        (false, true) => title,
        (true, false) => body,
        (true, true) => "ait-tui".to_owned(),
    }
}

/// OSC 9 notification: `ESC ] 9 ; <text> BEL`.
pub fn encode_osc9(title: &str, body: &str) -> String {
    let text = osc9_text(title, body);
    format!("\x1b]9;{text}\x07")
}

/// OSC 777 notification: `ESC ] 777 ; notify ; <title> ; <body> BEL`.
pub fn encode_osc777(title: &str, body: &str) -> String {
    let title = sanitize_notification_text(title, MAX_TITLE_CHARS, true);
    let body = sanitize_notification_text(body, MAX_BODY_CHARS, true);
    let title = if title.is_empty() {
        "ait-tui".to_owned()
    } else {
        title
    };
    format!("\x1b]777;notify;{title};{body}\x07")
}

/// Wrap an OSC sequence for tmux passthrough. tmux consumes one ESC, so the
/// wrapper supplies the first ESC and the inner sequence keeps its own:
/// `ESC P tmux ; ESC <sequence> ESC \`.
pub fn wrap_tmux_passthrough(sequence: &str) -> String {
    format!("\x1bPtmux;\x1b{sequence}\x1b\\")
}

/// Whether the process is running inside tmux (`$TMUX` is set and non-empty).
pub fn tmux_active() -> bool {
    std::env::var_os("TMUX").is_some_and(|value| !value.is_empty())
}

/// Encode the terminal output for one notification. BEL is always emitted
/// directly (tmux forwards bells); OSC 9 / OSC 777 are wrapped in a DCS
/// passthrough when running inside tmux.
pub fn encode_notification(method: NotifyMethod, title: &str, body: &str, in_tmux: bool) -> String {
    match method {
        NotifyMethod::Bell => encode_bell().to_owned(),
        NotifyMethod::Osc9 => {
            let sequence = encode_osc9(title, body);
            if in_tmux {
                wrap_tmux_passthrough(&sequence)
            } else {
                sequence
            }
        }
        NotifyMethod::Osc777 => {
            let sequence = encode_osc777(title, body);
            if in_tmux {
                wrap_tmux_passthrough(&sequence)
            } else {
                sequence
            }
        }
        NotifyMethod::Both => {
            let osc = encode_osc9(title, body);
            let osc = if in_tmux {
                wrap_tmux_passthrough(&osc)
            } else {
                osc
            };
            format!("{}{}", encode_bell(), osc)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_config_roundtrips_and_defaults_to_bell() {
        for method in NotifyMethod::all() {
            assert_eq!(NotifyMethod::parse(method.as_str()), Some(method));
            assert_eq!(NotifyMethod::from_config(method.as_str()), method);
            assert!(!method.label().is_empty());
        }
        assert_eq!(NotifyMethod::default(), NotifyMethod::Bell);
        assert_eq!(NotifyMethod::from_config("unknown"), NotifyMethod::Bell);
        assert_eq!(NotifyMethod::from_config(""), NotifyMethod::Bell);
    }

    #[test]
    fn bell_encoding_is_a_single_bel() {
        assert_eq!(
            encode_notification(NotifyMethod::Bell, "t", "b", false),
            "\x07"
        );
        assert_eq!(
            encode_notification(NotifyMethod::Bell, "t", "b", true),
            "\x07"
        );
    }

    #[test]
    fn osc9_encoding_matches_protocol() {
        assert_eq!(
            encode_notification(NotifyMethod::Osc9, "审批", "Agent 等待确认", false),
            "\x1b]9;审批: Agent 等待确认\x07"
        );
        assert_eq!(encode_osc9("", ""), "\x1b]9;ait-tui\x07");
        assert_eq!(encode_osc9("title", ""), "\x1b]9;title\x07");
        assert_eq!(encode_osc9("", "body"), "\x1b]9;body\x07");
    }

    #[test]
    fn osc777_encoding_matches_protocol() {
        assert_eq!(
            encode_notification(NotifyMethod::Osc777, "出错了", "Agent 回合失败", false),
            "\x1b]777;notify;出错了;Agent 回合失败\x07"
        );
        assert_eq!(encode_osc777("", ""), "\x1b]777;notify;ait-tui;\x07");
    }

    #[test]
    fn osc777_sanitizes_semicolons_and_control_injection() {
        let encoded = encode_osc777("a;b\x1b]52;c;evil", "line1\nline2\x07\x1b\\;tail");
        assert!(encoded.starts_with("\x1b]777;notify;"));
        assert!(encoded.ends_with('\x07'));
        // Exactly one OSC introducer and one terminator; no embedded controls.
        assert_eq!(encoded.matches("\x1b]").count(), 1);
        assert_eq!(encoded.matches('\x07').count(), 1);
        let inner = encoded
            .strip_prefix("\x1b]777;notify;")
            .unwrap()
            .strip_suffix('\x07')
            .unwrap();
        assert!(!inner.contains('\x1b'));
        assert!(!inner.contains('\x07'));
        assert!(!inner.contains('\n'));
        assert_eq!(
            inner.matches(';').count(),
            1,
            "only field separator remains: {inner}"
        );
        assert!(inner.contains("a；b"));
        assert!(inner.contains("line1 line2"));
    }

    #[test]
    fn osc9_sanitizes_control_injection_and_truncates() {
        let encoded = encode_osc9("title\x1b]9;forged", "body\r\n\x07more");
        assert_eq!(encoded.matches("\x1b]").count(), 1);
        assert_eq!(encoded.matches('\x07').count(), 1);
        assert!(!encoded.contains('\n'));
        assert!(!encoded.contains('\r'));
        assert!(encoded.contains("title ]9;forged: body more"));

        let long_title = "a".repeat(MAX_TITLE_CHARS + 20);
        let long_body = "b".repeat(MAX_BODY_CHARS + 20);
        let encoded = encode_osc9(&long_title, &long_body);
        let inner = encoded
            .strip_prefix("\x1b]9;")
            .unwrap()
            .strip_suffix('\x07')
            .unwrap();
        assert!(inner.ends_with('…'));
        let chars = inner.chars().count();
        assert!(chars <= MAX_TITLE_CHARS + MAX_BODY_CHARS + 3);
    }

    #[test]
    fn tmux_passthrough_wraps_only_osc_sequences() {
        let osc9 = encode_osc9("t", "b");
        let wrapped = encode_notification(NotifyMethod::Osc9, "t", "b", true);
        assert_eq!(wrapped, format!("\x1bPtmux;\x1b{osc9}\x1b\\"));
        assert_eq!(wrapped.matches("\x1bPtmux;\x1b").count(), 1);
        assert!(wrapped.ends_with("\x1b\\"));

        let osc777 = encode_osc777("t", "b");
        let wrapped = encode_notification(NotifyMethod::Osc777, "t", "b", true);
        assert_eq!(wrapped, format!("\x1bPtmux;\x1b{osc777}\x1b\\"));

        assert_eq!(
            encode_notification(NotifyMethod::Bell, "t", "b", true),
            "\x07"
        );

        let both = encode_notification(NotifyMethod::Both, "t", "b", true);
        assert_eq!(both, format!("\x07\x1bPtmux;\x1b{osc9}\x1b\\"));
        assert_eq!(
            encode_notification(NotifyMethod::Both, "t", "b", false),
            format!("\x07{osc9}")
        );
    }

    #[test]
    fn non_ascii_text_survives_sanitization() {
        let encoded = encode_osc777("任务已完成", "后台 Agent 完成");
        assert_eq!(encoded, "\x1b]777;notify;任务已完成;后台 Agent 完成\x07");
    }
}
