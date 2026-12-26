# 安全审查记录

> 结论：2026-12-19 首轮审查发现 2 高 / 1 中 / 3 低风险；2026-12-26 完成 `L2` 修复与增量审查加固（外部编辑器选项注入、诊断导出防 symlink/`0600`、`settings.json` 与 `model-catalog-cache.json` `0600` 权限）。H1/H2/M1/L1/L2/L3 均已修复。

## 审查范围

- 代码：`src/`（配置与 URL 归一化、daemon WebSocket 客户端、在线登录/Hub、状态解析、TUI 渲染、权限审批）
- 依赖：`Cargo.toml` / `Cargo.lock`（未运行 `cargo audit`，本机未安装）

## 风险清单

### 高

#### H1 权限审批栏不展示实际命令，存在“盲批”

- **位置**：`src/ui/mod.rs` `render_permission`；`src/client/protocol.rs` `PendingPermission::display_title` / `detail_summary`
- **现状**：审批栏只显示 `display_title()` 与 `description`，而 `display_title()` 只要 `title` 非空就返回 title，不再看 `detail`。daemon 对 bash 审批下发的 `title` 是固定文案 `Run Bash command on host`，`description` 是固定安全提示，真正要执行的命令只在 `detail.command` / `input.command` 中。
- **影响**：用户按 `y` 或点击 Allow 时看不到实际 shell 命令；写文件/编辑文件也只显示标题与路径摘要，超长命令被单行 `fit_text` 截断。`PendingPermission` 也未解析 `actions` / `input`，对 `question`、`plan` 等类型只有统一 allow/deny，语义不可靠。
- **建议**：审批栏优先完整展示 `detail_summary()`（shell 展示 command + cwd），支持多行/滚动；`title` 仅作标题。`actions`、`kind` 按协议分别处理。
- **状态**：已修复（`PendingPermission::bar_summary` 与 `render_permission` 优先展示真实操作目标：shell 命令 + `cwd`、文件路径、URL、搜索词，支持最多 2 行折行与对齐热区，另有 `Modal::PermissionDetail` 完整详情与多动作选择）

### 高

#### H2 远端 daemon 可走明文 `ws://`，Bearer token 明文传输

- **位置**：`src/config.rs` `normalize_url`；`src/client/mod.rs` `connect_and_handshake`；`readme.md` 远端连接示例
- **现状**：`normalize_url` 把裸 `host:port` 和 `http://` 一律转成 `ws://`，`connect_and_handshake` 随后直接携带 `Authorization: Bearer <token>`。README 远端示例就是 `--url ws://server:7316/v1/ws --token ...`。
- **影响**：连接非本机 daemon 时，token、Agent 对话内容、工具输出以明文经过网络，可被链路嗅探。
- **建议**：非 loopback 目标强制 `wss://`（或 `https://`），对远端 `ws://` 直接报错；仅允许 loopback 使用 `ws://`；同步修正 README 示例。
- **状态**：已修复（`src/config.rs` `normalize_url` 对非 loopback 的 `ws://` / `http://` 返回明确错误，裸远端 `host:port` 自动升级为 `wss://`，仅 `localhost` / `127.0.0.0/8` / `::1` 允许明文；`readme.md` 远端示例改为 `wss://` 并说明限制）

### 中

#### M1 `--log-file` 落盘完整会话内容且权限未收紧

- **位置**：`src/client/mod.rs` `Logger::log` 与收发日志；`src/main.rs` `client event: {event:?}`
- **现状**：日志记录最多 4000 字节的收发原文，`main.rs` 还把每个 `ClientEvent` 以 `Debug` 全文写入，包含 timeline 文本、工具命令与文件路径；文件用默认 `OpenOptions` 创建（通常按 umask 得到 `0644`），且会跟随已存在的符号链接。
- **影响**：启用 `--log-file` 后，同机其他用户可能读到会话与命令内容；日志文件本身可能含敏感信息。
- **建议**：创建时设 `0600`、不跟随 symlink；默认只记录元数据/方法名或脱敏；移除 `client event: {event:?}` 全文日志；README 明确日志敏感性。
- **状态**：已修复（`open_log_file_secure` 拒绝 symlink 并设置/收紧 `0600` 权限；收发日志与 `summarize_client_event` 仅记录方向、方法名、请求 ID、状态码与字节数，URL 剥离凭据与 query，不再落盘正文载荷）

### 低

#### L1 `--probe` 输出未过滤终端转义序列

- **位置**：`src/main.rs` `println!("{summary}")`；`src/client/mod.rs` `preview_item`
- **现状**：TUI 模式由 ratatui 0.29 过滤 control 字符；`--probe` 直接 `println!` 输出服务端提供的 timeline 文本、workspace 名、agent 标题，`preview_item` 仅合并空白字符，不剥离 ESC 等控制字符。
- **影响**：异常或恶意 daemon 可借 `--probe` 向终端注入转义序列。
- **建议**：probe 输出前统一过滤控制字符。
- **状态**：已修复（`src/client/mod.rs` `sanitize_probe_text` 剥离 CSI/OSC/C1 转义序列与控制字符，`preview_item` 与 `probe_workspace_line` / `probe_agent_line` / `probe_timeline_line` 覆盖全部 `--probe` 动态输出，新增单测覆盖 ESC/OSC/控制字符）

#### L2 `--token` 明文出现在进程参数

- **位置**：`src/config.rs` CLI 定义；`readme.md` 参数与示例
- **现状**：CLI token 会出现在 `ps` / `/proc/<pid>/cmdline` 与 shell history。
- **影响**：同机其他用户或命令历史记录可看到 daemon token。
- **建议**：文档不再推荐 `--token`，优先使用 `local-api.token` 或环境变量（并提示环境变量也可被同用户读取）。
- **状态**：已修复（`src/config.rs` `--token` CLI help 补充进程列表/shell history 暴露警告并优先推荐 `local-api.token` 或 `AIT_SERVER_TOKEN`；`readme.md` 同步标注风险并提示环境变量仍可被同用户读取）

#### L3 daemon WebSocket 会话未限制单条消息大小

- **位置**：`src/client/mod.rs` `connect_and_handshake`
- **现状**：在线 Hub 已把帧限制在约 1 MiB（`src/online/hub.rs`），但 daemon WebSocket 使用 `connect_async` 默认上限（tungstenite 默认消息 64 MiB / 帧 16 MiB）。
- **影响**：异常或恶意 daemon 可推送大消息造成内存/解析压力。
- **建议**：显式设置 `WebSocketConfig` 的 `max_message_size` / `max_frame_size`。
- **状态**：已修复（`src/client/mod.rs` `daemon_websocket_config()` 显式设置 `max_message_size = 16 MiB`、`max_frame_size = 4 MiB`，`handshake_with_hello` 改用 `connect_async_with_config` 并新增配置单测）

## 次要观察

- `save_saved_entry` 与 `installation_id` 先写文件再 `chmod 0600`，存在短暂权限窗口；内容仅自定义服务地址与安装 UUID，风险很低。

## 已确认的良好实践

- 在线登录使用 PKCE、随机 `state` 校验、仅绑定 `127.0.0.1` 的本地回调与 Host 校验；访问 token 仅保存在内存，不落盘、不写日志；HTTP 客户端禁用重定向并限制响应体 1 MiB。
- Hub 连接使用 `wss`、限制帧大小、校验 welcome / 节点 ID / 能力列表，`Authorization` header 标记为 sensitive。
- TUI 渲染路径由 ratatui 0.29 在 `Buffer::set_stringn` 过滤 control 字符；粘贴输入也过滤控制字符。
- `open_browser` 仅传构造后的已校验 URL，不经 shell 拼接。

## 2026-12-26 增量安全审计与修复

- **外部编辑器启动（`src/main.rs` `spawn_external_editor`、`src/file_tab.rs` `build_editor_args`）**：
  - 确认无 shell 拼接注入（直接使用 `std::process::Command::new(&program).args(&args)`）。
  - **已修复选项注入风险**：相对路径若以 `-` 开头（如 `-dangerous.rs`），原实现直接传参可能被编辑器误解析为选项；现针对常见编辑器在文件名以 `-` 开头时自动插入 `--` 分隔符，并补单元测试。
- **终端通知（`src/notify.rs`）**：
  - **确认无问题**：`sanitize_notification_text` 通过 `char::is_control()` 清洗全部 C0（含 `\x1b`、`\x07`、`\r`、`\n`）、DEL 与 C1 控制字符并折叠空白、限制长度；OSC 777 额外将 `;` 替换为全角 `；`；tmux 下 DCS passthrough 包裹在外层，内层无转义/控制字符。
- **诊断导出（`src/state/settings/host.rs` `write_report_file`）**：
  - **已修复 symlink 与权限风险**：原实现先 `path.exists()` 再 `fs::write`，存在 TOCTOU / symlink 覆盖风险且默认权限偏宽；现改为 `OpenOptions::new().write(true).create_new(true)`（`O_CREAT | O_EXCL` 原子新建、拒跟随目标文件 symlink、碰撞时追加 PID/UUID 重试）并显式设 Unix `0600` 权限，写入失败清理残留文件并补单测。
- **配置与缓存落盘（`src/settings.rs`、`src/model_catalog_cache.rs`）**：
  - **已确认原子写入与防 symlink**：两者均使用同目录 UUID 唯一临时文件 `create_new(true)` + `sync_all()` + `rename()`。
  - **已加固权限**：为两者的临时文件 `OpenOptions` 显式增加 Unix `0600` 权限并补断言。
- **截图生成脚本（`scripts/record_demo.py`）**：
  - **确认无问题**：临时 HTTP 服务仅绑定 `("127.0.0.1", 0)`；临时文件位于 `tempfile.TemporaryDirectory` 退出自动清理；所有 `subprocess.run` 均使用参数列表，无 `shell=True`。
