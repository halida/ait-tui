# Ait Rust TUI (`ait-tui`) MVP 设计方案

## 1. 目标与范围

在独立目录 `ait-tui` 中使用 **Rust + `ratatui` + `crossterm` + `tokio`** 构建 Ait 的终端客户端（TUI），直连本机或远端 `aitd`（WebSocket JSON-RPC），先跑通 Phase 1 MVP 核心闭环：

1. **零配置连接本机 daemon**：自动发现数据目录（按序检查 `~/.ait`、`~/.ait-server-desktop`、`~/.ait-server`）读取 `local-api.token` 与 `config.toml`（默认 `127.0.0.1:7316`），也支持 `--url` / `--token` / 环境变量覆盖。
2. **侧边栏导航**：展示 `Workspace` 与 `Agent` 列表，实时同步状态（`running` / `idle` / `error` / 待审批角标 `!`），支持上下选择、折叠侧边栏、刷新与自动重连。
3. **Agent 对话 Timeline**：加载并实时订阅当前选中 Agent 的对话流，支持用户消息、助手回复、工具调用/命令输出（可折叠/展开）、思考内容摘要、长内容流畅滚动（`j/k`、`PgUp/PgDn`、`g/G`、鼠标滚轮）。
4. **权限审批闭环**：全局感知任意 Agent 的待审批请求（顶部状态栏提醒 + `Ctrl+P` / `gp` 跳转），在对话区底部高亮展示待审批详情，支持快捷键一键审批（Allow / Deny）。
5. **交互控制**：底部输入框发送消息给当前 Agent、取消运行中的 Agent（`Ctrl+C` 或快捷键）、在当前 Workspace 下新建 Agent（选择可用 Provider/Model 与初始 Prompt）。

> **非目标（留待后续 Phase）**：暂不实现在线服务 Hub 远程中继登录、内嵌 PTY 终端模拟、Git Diff 视图、文件浏览器、Schedules/Scripts。

---

## 2. 技术栈与 Crate 依赖

独立 Cargo 项目（Rust 2024 edition，复用系统已安装的 Rust toolchain），依赖保持轻量：

- **TUI 框架**：`ratatui` + `crossterm`（开启 `event-stream` feature 结合 `tokio` 异步事件循环）
- **异步与网络**：`tokio`（`full`）、`tokio-tungstenite`（WebSocket 客户端）、`futures-util`
- **序列化与协议**：`serde`、`serde_json`、`uuid`（v4）、`chrono`
- **CLI 与配置**：`clap`（derive）、`anyhow`、`dirs`、`toml`
- **文本与排版**：`unicode-width`（精确处理中文/CJK 宽字符折行与光标）

---

## 3. Ait Daemon 协议规格（已对照 `ait-app` 源码核实）

参考源码目录：`ait-app/crates/model/src/server.rs`、`crates/api/src/`、`crates/provider/runtime/src/`、`packages/client/src/`。

### 3.1 连接与鉴权

- **WebSocket URL**：`ws://<host>:<port>/v1/ws`（默认 `ws://127.0.0.1:7316/v1/ws`）
- **鉴权 Header**：`Authorization: Bearer <token>`
- **本机 Token 自动发现顺序**：
  1. CLI `--token` 或环境变量 `AIT_SERVER_TOKEN`
  2. 按序查找以下目录中的 `local-api.token`（trim 尾部 `\r\n`）：
     - `$AIT_DATA_DIR`（若设置）
     - `~/.ait`
     - `~/.ait-server-desktop`
     - `~/.ait-server`
  3. 监听地址默认 `127.0.0.1:7316`，若同目录存在 `config.toml` 且含 `listen` 字段则优先使用。

### 3.2 应用层握手（关键！）

WS 建连后第一条消息必须是 `hello`，且**必须在 `capabilities` 中显式列出需要调用的方法名**，否则 daemon 会拒绝未协商的方法并返回 `UnsupportedCapability`：

```json
{
  "type": "hello",
  "protocol": { "major": 1, "min_minor": 0, "max_minor": 0 },
  "client_id": "ait-tui",
  "capabilities": [
    "server.info",
    "connection.ping",
    "server.status.subscribe",
    "subscription.release.request",
    "workspace.list.request",
    "agent.list.request",
    "agent.get.request",
    "agent.create.request",
    "agent.message.send.request",
    "agent.cancel.request",
    "agent.permission.resolve.request",
    "agent.timeline.get.request",
    "agent.timeline.set_subscription.request",
    "provider.available.list.request",
    "provider.models.list.request"
  ],
  "required_capabilities": []
}
```

服务端返回：
```json
{
  "type": "server_info",
  "info": { ... },
  "connection_id": "...",
  "negotiated_capabilities": [ ... ]
}
```

### 3.3 消息信封（Envelope）

- **客户端请求 (`ClientMessage::Request`)**：
  ```json
  {
    "type": "request",
    "request_id": "<uuid>",
    "method": "<method_name>",
    "params": { ... }
  }
  ```
- **服务端响应 (`ServerMessage::Response` / `Error`)**：
  ```json
  { "type": "response", "request_id": "<uuid>", "result": { ... } }
  { "type": "error", "request_id": "<uuid>", "code": "...", "message": "...", "retryable": false }
  ```
- **服务端推送事件 (`ServerMessage::Event`)**：
  ```json
  { "type": "event", "method": "<event_method>", "params": { ... } }
  ```

### 3.4 MVP 核心 RPC 与事件

实现前需直接对照 `ait-app/crates/` 与 `packages/client/src/daemon-client.ts` 核对每个请求/响应与事件的精确字段：

| 能力 | Method / Event | 说明 |
|---|---|---|
| 工作区列表 | `workspace.list.request` + 事件 `workspace.update` | 获取所有 workspace（可带 `subscribe` 或初始拉取+定时/事件刷新） |
| Agent 列表 | `agent.list.request` + 事件 `agent.update` | 拉取 active agents（含 status、title、workspaceId、pendingPermissions 等） |
| Timeline 拉取 | `agent.timeline.get.request` | 按 `agentId` + `direction: "tail"` 拉取最近对话条目 |
| Timeline 订阅 | `agent.timeline.set_subscription.request` | 传入 `agentIds: [selected_agent_id]`，接收增量/替换事件（如 `agent.timeline.append` / `agent.timeline.replacement` 等，按 `ait-app` 源码核实精确事件名与条目结构） |
| 发送消息 | `agent.message.send.request` | 传入 `agentId`、`text`、`messageId`（UUID） |
| 取消运行 | `agent.cancel.request` | 传入 `agentId` |
| 权限审批 | `agent.permission.resolve.request` | 传入 `agentId`、`requestId`、`response`（具体结构对照 `packages/client/src/permission-response.ts` 与 `crates/provider/runtime`） |
| 可用 Provider/Model | `provider.available.list.request`、`provider.models.list.request` | 新建 Agent 弹窗选择 provider/model |
| 新建 Agent | `agent.create.request` | 在当前 workspace 创建并启动 Agent |

---

## 4. 模块架构

```text
ait-tui/
├── Cargo.toml
├── DESIGN.md
└── src/
    ├── main.rs            # CLI 参数解析、初始化终端/日志、启动主循环
    ├── config.rs          # 自动发现 ~/.ait* data-dir、读取 token & listen addr
    ├── client/
    │   ├── mod.rs         # DaemonClient：WS 建连、Hello 握手、RPC request/response 关联、事件广播、自动重连
    │   └── protocol.rs    # 信封结构 + 核心业务 DTO（宽松反序列化 + serde_json::Value 兜底，避免未知字段崩溃）
    ├── state/
    │   ├── mod.rs         # AppState：连接状态、workspaces、agents、timelines、focus、输入缓冲、弹窗状态、待审批队列
    │   └── timeline.rs    # Timeline 条目归并（按 seq 排序/去重/epoch 替换）与文本格式化
    └── ui/
        ├── mod.rs         # 整体布局渲染（Header + Sidebar + Main Timeline + Permission Bar + Composer + Status Bar）
        ├── sidebar.rs     # Workspace / Agent 树形列表与状态徽标
        ├── timeline.rs    # 对话流渲染、工具调用折叠/展开、中文宽字符折行与滚动
        ├── composer.rs    # 多行/单行输入编辑（支持中文宽字符退格、光标移动）
        ├── modal.rs       # 新建 Agent 弹窗 & 帮助面板（`?`）
        └── input.rs       # 键盘与鼠标事件路由（Normal / Insert / Modal 模式）
```

### 关键架构原则

1. **异步解耦**：WS 读写在独立 Tokio task 中运行，通过 `mpsc` channel 与 UI 主循环通信（`ClientCommand` → client task，`ClientEvent` → UI loop），UI 永不阻塞。
2. **协议容错**：`aitd` 响应字段丰富且可能随版本演进，DTO 结构体一律**不加 `deny_unknown_fields`**，未知 timeline item 类型优雅降级为 `[<kind>]` 文本摘要，绝不 panic。
3. **可观测调试**：提供 `--log-file <path>`（默认不向 stdout/stderr 打印以免破坏 TUI），方便排查协议报文和状态变化。

---

## 5. 界面布局与快捷键

```text
┌─ Ait TUI │ ws://127.0.0.1:7316 [Connected] │ Agents: 4 │ ! 1 Pending Approval ─────────┐
│ Workspaces / Agents (28%) │ Agent: fix-login-bug [codex · running]                      │
│                           │                                                             │
│ ▼ ait                     │ [You]                                                       │
│   ● fix-login-bug     !   │ 请帮我检查登录超时问题                                         │
│   ○ refactor-api          │                                                             │
│ ▼ my-notes                │ [Assistant]                                                 │
│   ○ summarize-doc         │ 我先读取认证模块代码...                                        │
│                           │ ▸ [Tool: read_file] src/auth.rs (ok)  <Enter 展开>          │
│                           │                                                             │
│                           ├─────────────────────────────────────────────────────────────┤
│                           │ ! PERMISSION REQUIRED: bash `cargo test`                    │
│                           │   [y] Allow   [n] Deny   [Tab] Focus                        │
│                           ├─────────────────────────────────────────────────────────────┤
│                           │ > 输入消息... (Enter 发送, Alt+Enter 换行, Esc 返回导航)    │
└─ [i]输入 [j/k]移动 [Tab]切焦点 [n]新建 [x]取消 [b]侧栏 [r]刷新 [?]帮助 [q]退出 ──────────┘
```

### 核心快捷键

- **全局**：`Ctrl+C`（若在运行中的 Agent 且确认/或直接按 `x` 取消；无焦点输入时退出）、`Ctrl+Q` 退出、`Ctrl+B` 折叠/展开侧边栏、`?` 打开/关闭快捷键帮助。
- **Normal 模式（导航）**：
  - `Tab` / `Shift+Tab`：在 Sidebar 与 Timeline 间切换焦点
  - `j` / `k` / `↑` / `↓`：侧边栏切换 Agent，或 Timeline 上下滚动
  - `PgUp` / `PgDn` / `g` / `G`：Timeline 翻页 / 跳顶 / 跳底（自动跟踪最新输出）
  - `Enter` / `Space`：在 Timeline 中折叠/展开工具调用详情
  - `i` / `a`：进入 Composer 输入模式
  - `n`：打开新建 Agent 弹窗
  - `x`：取消当前运行中的 Agent
  - `y` / `d`：当当前 Agent 存在待审批权限时，直接 Allow / Deny
  - `p`：跳转到下一个待审批的 Agent
  - `r`：手动刷新列表与当前 Timeline
  - `q`：退出
- **Insert 模式（Composer）**：
  - `Enter`：发送消息（空消息不发送）
  - `Alt+Enter`：换行（无需 tmux 配置；`Shift+Enter` 在支持 CSI-u 时可选）
  - `Esc`：退回 Normal 模式

---

## 6. 测试与验收标准

1. **单元测试**：
   - `config`：验证 data-dir 查找顺序、token 读取与换行 trim、`config.toml` 解析。
   - `protocol` & `timeline`：验证 Hello/Request/Response/Event 序列化与反序列化、timeline 按 `seq` 增量归并与 epoch 替换逻辑。
   - `ui`：使用 `ratatui::backend::TestBackend` 验证主布局、侧边栏、Timeline、权限条、新建弹窗在典型终端尺寸（如 120×36、80×24）下正常渲染不 panic。
2. **本机实测（集成验证）**：
   - 新增一个 `--probe`（或 `--smoke-test`）非交互模式子命令/参数：连接本机 `127.0.0.1:7316` 的 `aitd`，完成 Hello 握手、拉取 `workspace.list.request`、`agent.list.request` 和首个 agent 的 `agent.timeline.get.request`，打印摘要并退出码为 0。
   - 用 `cargo test` 全部通过、`cargo clippy --all-targets` 无 error、`cargo run -- --probe` 实测成功连上本机运行中的 `aitd`。
