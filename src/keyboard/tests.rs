use super::*;

#[test]
fn protocol_emits_kitty_push_and_conditional_modify_other_keys() {
    let mut out = Vec::new();
    KeyboardProtocol::new(false).write_enable(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b[>1u");

    let mut out = Vec::new();
    KeyboardProtocol::new(true).write_enable(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b[>1u\x1b[>4;2m");

    let mut out = Vec::new();
    KeyboardProtocol::new(true).write_disable(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b[>4;0m\x1b[<1u");

    let mut out = Vec::new();
    KeyboardProtocol::new(false)
        .write_disable(&mut out)
        .unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b[<1u");
}

#[test]
fn tmux_support_requires_extended_keys_and_csi_u_format() {
    assert!(parse_tmux_keyboard_support(
        "extended-keys on\nextended-keys-format csi-u\nmouse on\n"
    ));
    assert!(parse_tmux_keyboard_support(
        "extended-keys always\nextended-keys-format csi-u\n"
    ));
    assert!(parse_tmux_keyboard_support(
        "extended-keys on\nextended-keys-format CSI-U\n"
    ));

    // Legacy tmux / xterm modifyOtherKeys output would be dropped by
    // crossterm's parser, so the request must stay off.
    assert!(!parse_tmux_keyboard_support(
        "extended-keys off\nextended-keys-format csi-u\n"
    ));
    assert!(!parse_tmux_keyboard_support(
        "extended-keys on\nextended-keys-format xterm\n"
    ));
    assert!(!parse_tmux_keyboard_support(
        "extended-keys off\nextended-keys-format xterm\n"
    ));
    assert!(!parse_tmux_keyboard_support("extended-keys on\n"));
    assert!(!parse_tmux_keyboard_support("extended-keys-format csi-u\n"));
    assert!(!parse_tmux_keyboard_support(""));
}

#[test]
fn tmux_protocol_only_enables_modify_other_keys_when_supported() {
    let compatible = "extended-keys on\nextended-keys-format csi-u\n";
    let protocol = from_tmux_options(true, Some(compatible));
    assert!(protocol.requests_modify_other_keys());
    let mut out = Vec::new();
    protocol.write_enable(&mut out).unwrap();
    assert_eq!(
        out, b"\x1b[>1u\x1b[>4;2m",
        "tmux-compatible panes need both Kitty push and modifyOtherKeys mode 2"
    );

    // Not inside tmux: keep Kitty only.
    let protocol = from_tmux_options(false, Some(compatible));
    assert!(!protocol.requests_modify_other_keys());

    // Unsupported tmux configurations degrade to Kitty-only, preserving
    // Enter/Ctrl+J/Alt+Enter legacy behavior without dropping modified keys.
    let legacy = "extended-keys on\nextended-keys-format xterm\n";
    let protocol = from_tmux_options(true, Some(legacy));
    assert!(!protocol.requests_modify_other_keys());
    let mut out = Vec::new();
    protocol.write_enable(&mut out).unwrap();
    assert_eq!(out, b"\x1b[>1u");
    let mut out = Vec::new();
    protocol.write_disable(&mut out).unwrap();
    assert_eq!(out, b"\x1b[<1u");

    // Host default tmux (extended-keys off + xterm format) must also keep
    // Kitty-only so Alt+Enter/ESC CR/Ctrl+J stay intact.
    let default_legacy = "extended-keys off\nextended-keys-format xterm\n";
    let protocol = from_tmux_options(true, Some(default_legacy));
    assert!(!protocol.requests_modify_other_keys());

    // Unknown tmux options (missing binary/older tmux/error) also degrade.
    let protocol = from_tmux_options(true, None);
    assert!(!protocol.requests_modify_other_keys());
}

#[test]
fn help_hint_uses_alt_enter_without_tmux_config() {
    assert!(COMPOSER_NEWLINE_HINT.contains("Alt+Enter"));
    assert!(!COMPOSER_NEWLINE_HINT.contains("extended-keys"));
    assert!(!COMPOSER_NEWLINE_HINT.contains("csi-u"));
}
