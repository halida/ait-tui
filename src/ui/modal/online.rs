use super::*;

pub(super) fn wrap_modal_url(url: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in url.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > width && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += w;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub(super) fn render_online(frame: &mut Frame, area: Rect, state: &mut AppState) -> ModalLayout {
    let Some(modal) = (match &state.modal {
        Some(Modal::Online(modal)) => Some(modal.clone()),
        _ => None,
    }) else {
        return ModalLayout::default();
    };
    let showing_url = state.online_active
        && matches!(state.online.phase, OnlinePhase::SigningIn)
        && state.online.browser_url.is_some();
    let rect = if showing_url {
        area
    } else {
        centered_rect(area, 78, 24)
    };
    let mut layout = ModalLayout {
        rect,
        ..Default::default()
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .title(Span::styled(
            " Online Service ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return layout;
    }
    let width = inner.width as usize;
    let max_lines = inner.height as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let hint = |text: &str| {
        Line::from(Span::styled(
            fit_text(text, width),
            Style::default().fg(Color::DarkGray),
        ))
    };

    if !state.online_active {
        if modal.editing_custom {
            lines.push(Line::from(Span::styled(
                fit_text("Sign in to a custom Ait service.", width),
                Style::default().fg(Color::White),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "Use the HTTPS API base of a service you trust. Your browser will open that service.",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text("Service URL", width),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            let style = Style::default().fg(Color::White);
            let prefix = "  › ";
            let budget = width.saturating_sub(display_width(prefix)).max(1);
            let mut spans = vec![Span::styled(prefix, style)];
            spans.extend(cursor_line_spans(
                modal.custom_url.text(),
                modal.custom_url.cursor(),
                budget,
                style,
            ));
            lines.push(Line::from(spans));
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if lines.len() < max_lines {
                lines.push(hint("Enter 登录   Esc 返回   Ctrl+U 清空"));
            }
        } else {
            lines.push(Line::from(Span::styled(
                fit_text(
                    "Sign in with your browser to see online hosts and manage remote access.",
                    width,
                ),
                Style::default().fg(Color::White),
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                fit_text(
                    if modal.manual {
                        "Login mode: Remote / SSH (paste redirected URL)"
                    } else {
                        "Login mode: Local browser callback (127.0.0.1)"
                    },
                    width,
                ),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(""));
            for (index, label) in ONLINE_ENTRY_LABELS.iter().enumerate() {
                let selected = index == modal.choice;
                let marker = if selected { "❯" } else { " " };
                let text = format!(" {marker} {label}");
                let style = if selected {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                let row_y = inner.y + lines.len() as u16;
                if row_y < inner.y + inner.height {
                    layout.provider_rows.push((row_y, index));
                }
                let mut line = Line::from(Span::styled(fit_text(&text, width), style));
                if state.is_hovered(&ClickKind::OnlineChoice(index)) {
                    apply_line_hover_bg(&mut line, width, false);
                } else if selected {
                    apply_selected_line(&mut line, width);
                }
                lines.push(line);
            }
            if modal.choice == 3 && !modal.custom_url.text().trim().is_empty() {
                lines.push(Line::from(Span::styled(
                    fit_text(
                        &format!("  current: {}  (e 修改)", modal.custom_url.text().trim()),
                        width,
                    ),
                    Style::default().fg(Color::Gray),
                )));
            }
            if let Some(error) = &modal.error {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if lines.len() < max_lines {
                lines.push(hint(
                    "↑/↓ j/k 选择   Tab 本地/远程   e 改地址   Enter 登录   Esc 关闭",
                ));
            }
        }
    } else {
        let snapshot = &state.online;
        let name = if snapshot.name.trim().is_empty() {
            "Ait account".to_owned()
        } else {
            snapshot.name.clone()
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("登录名: {name}"), width),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )));
        // Mirror the ait-app online service page: entry choice, resolved
        // center address, and account expiry (never-expires when unset).
        let entry_label = match state.online_saved.mode.as_str() {
            "cn" => ONLINE_ENTRY_LABELS[1],
            "global" => ONLINE_ENTRY_LABELS[2],
            "custom" => ONLINE_ENTRY_LABELS[3],
            _ => ONLINE_ENTRY_LABELS[0],
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("服务入口: {entry_label}"), width),
            Style::default().fg(Color::Gray),
        )));
        let center = if snapshot.center.trim().is_empty() {
            "auto"
        } else {
            snapshot.center.as_str()
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("当前连接地址: {center}"), width),
            Style::default().fg(Color::Gray),
        )));
        let signed_in = matches!(
            snapshot.phase,
            OnlinePhase::Connecting | OnlinePhase::Online | OnlinePhase::Retrying(_)
        );
        if signed_in {
            let expires = snapshot.account_expires_at.as_deref().unwrap_or("永不过期");
            lines.push(Line::from(Span::styled(
                fit_text(&format!("账号到期时间: {expires}"), width),
                Style::default().fg(Color::Gray),
            )));
        }
        let (status, color) = match &snapshot.phase {
            OnlinePhase::SigningIn => {
                ("Finish signing in in your browser.".to_owned(), Color::Blue)
            }
            OnlinePhase::Connecting => ("正在连接在线服务…".to_owned(), Color::Blue),
            OnlinePhase::Online => ("已登录在线服务".to_owned(), Color::Green),
            OnlinePhase::Retrying(error) => {
                (format!("{error}，正在恢复连接…"), Color::Yellow)
            }
            OnlinePhase::Failed(error) => (error.clone(), Color::Red),
            OnlinePhase::SignedOut => ("Signed out".to_owned(), Color::Gray),
        };
        lines.push(Line::from(Span::styled(
            fit_text(&format!("状态: {status}"), width),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
        if matches!(snapshot.phase, OnlinePhase::SigningIn)
            && let Some(url) = snapshot.browser_url.as_deref()
        {
            lines.push(Line::from(""));
            if snapshot.awaiting_callback {
                lines.push(Line::from(Span::styled(
                    "Open this URL in a browser on any machine (auto-copied; Ctrl+Y copies again):",
                    Style::default().fg(Color::Gray),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    "Login URL ready (Ctrl+Y copies again). If the browser did not open:",
                    Style::default().fg(Color::Gray),
                )));
            }
            for chunk in wrap_modal_url(url, width.saturating_sub(2)) {
                lines.push(Line::from(Span::styled(
                    format!("  {chunk}"),
                    Style::default().fg(Color::Yellow),
                )));
            }
            // The OSC 52 clipboard path can truncate long URLs (tmux/SSH/
            // terminal limits); the file copy below is always intact.
            lines.push(Line::from(Span::styled(
                fit_text("完整 URL 已保存到: ~/.config/ait-tui/login-url.txt", width),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "复制被截断时，在本地终端执行 (<host> 换成本机名):",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "  ssh <host> 'cat ~/.config/ait-tui/login-url.txt' | pbcopy",
                    width,
                ),
                Style::default().fg(Color::Yellow),
            )));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "  Linux 把 pbcopy 换成 wl-copy 或 xclip -selection clipboard",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
        }
        if matches!(snapshot.phase, OnlinePhase::SigningIn) && snapshot.awaiting_callback {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "After signing in, copy the full redirected URL from the browser address bar and paste it here:",
                    width,
                ),
                Style::default().fg(Color::Cyan),
            )));
            let style = Style::default().fg(Color::White);
            let prefix = "  › ";
            let budget = width.saturating_sub(display_width(prefix)).max(1);
            let mut spans = vec![Span::styled(prefix, style)];
            spans.extend(cursor_line_spans(
                modal.callback_url.text(),
                modal.callback_url.cursor(),
                budget,
                style,
            ));
            lines.push(Line::from(spans));
            if let Some(error) = snapshot
                .callback_error
                .as_deref()
                .or(modal.error.as_deref())
            {
                lines.push(Line::from(Span::styled(
                    fit_text(&format!("! {error}"), width),
                    Style::default().fg(Color::Red),
                )));
            }
            if lines.len() < max_lines {
                lines.push(hint(
                    "粘贴/输入回调 URL 后 Enter 提交   Ctrl+Y 复制登录 URL   Esc 关闭",
                ));
            }
        } else if lines.len() < max_lines && matches!(snapshot.phase, OnlinePhase::SigningIn) {
            lines.push(hint("Ctrl+Y 复制登录 URL   Esc 关闭   x 取消登录"));
        }
        if !snapshot.hosts.is_empty() {
            lines.push(Line::from(""));
            let online_count = snapshot.hosts.iter().filter(|host| host.online()).count();
            lines.push(Line::from(Span::styled(
                format!(
                    "在线主机（{} 台在线 · 共 {} 台）",
                    online_count,
                    snapshot.hosts.len()
                ),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
            for host in &snapshot.hosts {
                let online = host.online();
                let dot = if online { "●" } else { "○" };
                let dot_style = if online {
                    Style::default().fg(Color::Green)
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                let mut spans = vec![
                    Span::styled(format!(" {dot} "), dot_style),
                    Span::styled(
                        host.label(),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                let subtitle = [host.platform.as_deref(), host.app_version.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                if !subtitle.is_empty() {
                    spans.push(Span::styled(
                        format!("  {subtitle}"),
                        Style::default().fg(Color::Gray),
                    ));
                }
                if !online {
                    spans.push(Span::styled(
                        format!("  {}", host.state),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                lines.push(Line::from(spans));
            }
        } else if matches!(snapshot.phase, OnlinePhase::Online) {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                fit_text(
                    "No hosts registered. Sign in on a computer and authorize its daemon.",
                    width,
                ),
                Style::default().fg(Color::Gray),
            )));
        }
        if lines.len() < max_lines && !matches!(snapshot.phase, OnlinePhase::SigningIn) {
            lines.push(hint(
                "Esc 关闭   Ctrl+Y 复制登录 URL (登录时)   x 取消/退出登录",
            ));
        }
    }

    let max_scroll = lines.len().saturating_sub(max_lines);
    let scroll = (modal.scroll as usize).min(max_scroll);
    if let Some(Modal::Online(modal)) = &mut state.modal {
        modal.scroll = scroll as u16;
    }
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(max_lines).collect();
    frame.render_widget(Paragraph::new(visible), inner);
    layout
}

