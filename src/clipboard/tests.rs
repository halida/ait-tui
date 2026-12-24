use std::collections::HashMap;

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    program: String,
    args: Vec<String>,
    envs: Vec<(String, String)>,
    input: String,
}

#[derive(Default)]
struct FakeHost {
    env: HashMap<String, String>,
    wayland: Option<(String, String)>,
    macos: bool,
    outcomes: HashMap<String, Result<(), String>>,
    calls: Vec<Call>,
    terminal: Vec<u8>,
    terminal_fails: bool,
}

impl ClipboardHost for FakeHost {
    fn env(&self, key: &str) -> Option<String> {
        self.env.get(key).cloned()
    }

    fn wayland_env(&self) -> Option<(String, String)> {
        self.wayland.clone()
    }

    fn is_macos(&self) -> bool {
        self.macos
    }

    fn run(
        &mut self,
        program: &str,
        args: &[&str],
        envs: &[(&str, &str)],
        input: &str,
    ) -> Result<(), String> {
        self.calls.push(Call {
            program: program.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            envs: envs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            input: input.to_owned(),
        });
        match self.outcomes.get(program) {
            Some(Ok(())) => Ok(()),
            Some(Err(error)) => Err(error.clone()),
            None => Err(format!("{program}: No such file or directory")),
        }
    }

    fn write_terminal(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.terminal_fails {
            return Err(std::io::Error::other("stdout closed"));
        }
        self.terminal.extend_from_slice(bytes);
        Ok(())
    }
}

#[test]
fn prefers_local_wayland_clipboard_over_tmux_and_osc52() {
    let mut host = FakeHost::default();
    host.env
        .insert("TMUX".to_owned(), "/tmp/tmux,1,0".to_owned());
    host.wayland = Some(("wayland-1".to_owned(), "/run/user/1000".to_owned()));
    host.outcomes.insert("wl-copy".to_owned(), Ok(()));

    let result = copy_with("回复内容", &mut host);

    assert_eq!(result.method, Some(CopyMethod::WlCopy));
    assert!(result.is_ok());
    assert_eq!(host.calls.len(), 1);
    assert_eq!(host.calls[0].program, "wl-copy");
    assert!(host.calls[0].args.is_empty());
    assert_eq!(host.calls[0].input, "回复内容");
    assert_eq!(
        host.calls[0].envs,
        vec![
            ("WAYLAND_DISPLAY".to_owned(), "wayland-1".to_owned()),
            ("XDG_RUNTIME_DIR".to_owned(), "/run/user/1000".to_owned()),
        ]
    );
    assert!(host.terminal.is_empty());
}

#[test]
fn falls_back_from_wl_copy_to_xclip_then_xsel() {
    let mut host = FakeHost {
        wayland: Some(("wayland-1".to_owned(), "/run/user/1000".to_owned())),
        ..Default::default()
    };
    host.env.insert("DISPLAY".to_owned(), ":0".to_owned());
    host.outcomes
        .insert("wl-copy".to_owned(), Err("wl-copy: exit 1".to_owned()));
    host.outcomes
        .insert("xclip".to_owned(), Err("xclip: exit 1".to_owned()));
    host.outcomes.insert("xsel".to_owned(), Ok(()));

    let result = copy_with("hello", &mut host);

    assert_eq!(result.method, Some(CopyMethod::Xsel));
    let programs: Vec<&str> = host
        .calls
        .iter()
        .map(|call| call.program.as_str())
        .collect();
    assert_eq!(programs, vec!["wl-copy", "xclip", "xsel"]);
    assert_eq!(host.calls[1].args, vec!["-selection", "clipboard", "-in"]);
    assert_eq!(host.calls[2].args, vec!["--clipboard", "--input"]);
}

#[test]
fn uses_tmux_load_buffer_when_no_local_display() {
    let mut host = FakeHost::default();
    host.env
        .insert("TMUX".to_owned(), "/tmp/tmux,1,0".to_owned());
    host.outcomes.insert("tmux".to_owned(), Ok(()));

    let result = copy_with("agent-1", &mut host);

    assert_eq!(result.method, Some(CopyMethod::Tmux));
    assert_eq!(host.calls.len(), 2);
    assert_eq!(host.calls[0].program, "tmux");
    assert_eq!(
        host.calls[0].args,
        vec!["load-buffer", "-w", "-b", "ait-tui-clip", "-"]
    );
    assert_eq!(host.calls[0].input, "agent-1");
    assert_eq!(
        host.calls[1].args,
        vec!["delete-buffer", "-b", "ait-tui-clip"]
    );
    assert!(host.terminal.is_empty());
}

#[test]
fn writes_direct_osc52_outside_tmux() {
    let mut host = FakeHost::default();

    let result = copy_with("hello", &mut host);

    assert_eq!(result.method, Some(CopyMethod::Osc52));
    assert!(host.calls.is_empty());
    assert_eq!(host.terminal, b"\x1b]52;c;aGVsbG8=\x07");
}

#[test]
fn tmux_falls_back_to_direct_osc52_when_command_fails() {
    let mut host = FakeHost::default();
    host.env
        .insert("TMUX".to_owned(), "/tmp/tmux,1,0".to_owned());
    host.outcomes
        .insert("tmux".to_owned(), Err("tmux: no server".to_owned()));

    let result = copy_with("hi", &mut host);

    assert_eq!(result.method, Some(CopyMethod::Osc52));
    assert_eq!(host.terminal, b"\x1b]52;c;aGk=\x07");
}

#[test]
fn reports_failure_and_actionable_hints_when_all_backends_fail() {
    let mut host = FakeHost {
        wayland: Some(("wayland-1".to_owned(), "/run/user/1000".to_owned())),
        terminal_fails: true,
        ..Default::default()
    };
    host.env
        .insert("TMUX".to_owned(), "/tmp/tmux,1,0".to_owned());
    host.outcomes
        .insert("wl-copy".to_owned(), Err("wl-copy: exit 1".to_owned()));
    host.outcomes
        .insert("tmux".to_owned(), Err("tmux: no server".to_owned()));

    let result = copy_with("body", &mut host);

    assert!(!result.is_ok());
    assert_eq!(result.method, None);
    let error = result.error.as_deref().expect("error detail");
    assert!(error.contains("wl-copy"), "{error}");
    assert!(error.contains("tmux"), "{error}");
    assert!(error.contains("OSC 52"), "{error}");
    let tmux_hint = failure_message(&result, true);
    assert!(tmux_hint.starts_with("复制失败："), "{tmux_hint}");
    assert!(tmux_hint.contains("set -g set-clipboard on"), "{tmux_hint}");
    let plain_hint = failure_message(&result, false);
    assert!(plain_hint.contains("OSC 52"), "{plain_hint}");
    assert!(plain_hint.contains("wl-copy"), "{plain_hint}");
}

#[test]
fn no_available_backend_reports_failure() {
    let mut host = FakeHost {
        terminal_fails: true,
        ..Default::default()
    };

    let result = copy_with("solo", &mut host);

    assert!(!result.is_ok());
    assert_eq!(result.error.as_deref(), Some("OSC 52: stdout closed"));
}

#[test]
fn pbcopy_is_preferred_on_macos() {
    let mut host = FakeHost {
        macos: true,
        wayland: Some(("wayland-1".to_owned(), "/run/user/1000".to_owned())),
        ..Default::default()
    };
    host.outcomes.insert("pbcopy".to_owned(), Ok(()));

    let result = copy_with("mac", &mut host);

    assert_eq!(result.method, Some(CopyMethod::Pbcopy));
    assert_eq!(host.calls.len(), 1);
    assert_eq!(host.calls[0].program, "pbcopy");
    assert_eq!(host.calls[0].input, "mac");
}

#[test]
fn empty_text_is_rejected_without_touching_backends() {
    let mut host = FakeHost::default();

    let result = copy_with("", &mut host);

    assert!(!result.is_ok());
    assert_eq!(result.error.as_deref(), Some("没有可复制的内容"));
    assert!(host.calls.is_empty());
    assert!(host.terminal.is_empty());
}

#[test]
fn osc52_encodes_utf8_payload() {
    let sequence = osc52_sequence("中文");
    assert_eq!(sequence, "\x1b]52;c;5Lit5paH\x07");
}

#[test]
fn discovers_first_wayland_socket_in_runtime_dir() {
    use std::os::unix::net::UnixListener;

    let dir = std::env::temp_dir().join(format!("ait-tui-wayland-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("temp runtime dir");
    let _listener = UnixListener::bind(dir.join("wayland-3")).expect("wayland socket");
    std::fs::write(dir.join("wayland-0.lock"), "").expect("lock file");
    std::fs::write(dir.join("wayland-1"), "").expect("regular file");

    assert_eq!(discover_wayland_display(&dir).as_deref(), Some("wayland-3"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn system_backend_enforces_command_timeout() {
    let mut host = SystemClipboard::with_timeout(Duration::from_millis(50));

    let error = host
        .run("sleep", &["5"], &[], "")
        .expect_err("sleep should time out");
    assert!(error.contains("超时"), "{error}");
}
