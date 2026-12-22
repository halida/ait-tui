# `ait-tui` 架构分析、测试先行策略与重构方案

> 结论：`ait-tui` 已从轻量 MVP 演进为 8.4 万行（生产 ~5.7 万行、测试 ~2.7 万行）的全功能终端客户端。底层单向事件流与异步 WS 解耦骨架扎实，**不推倒重写**；通过 **M0–M7 八个测试先行、可独立验证的渐进阶段**，依次治理上帝对象、无类型 RPC、集中热区漂移、空转重绘、重复子系统与安全遗留项。

---

## 1. 现状与核心架构问题

### 1.1 代码规模基线（2026-12-22，commit `a8a1e2f`）

- 总计 84,366 行（生产 56,979 行，测试 27,387 行，437 个 `#[test]`）。
- 巨型热点文件（仅生产代码）：
  - `src/state/mod.rs`：9,807 行（`AppState` 68 字段，12 个 `state/*.rs` 合计 600+ 个 `impl AppState` 方法）
  - `src/ui/input.rs`：3,909 行（`handle_mouse` 818 行）
  - `src/ui/modal.rs`：3,177 行
  - `src/ui/bot.rs`：2,743 行
  - `src/state/schedules.rs`：2,496 行
  - `src/state/bot_agents.rs`：2,004 行
  - `src/ui/mod.rs`：1,483 行 prod + 7,502 行 test

### 1.2 六大问题

1. **`AppState` 上帝对象与水平切分爆炸**：每加一个功能横跨 6–8 个文件；侧边栏 4 个互斥面板是 4 个并行 `Option`；Bot/File Tab 靠 `bot-tab:`/`file-tab:` 前缀和每帧重建 `synthetic_agents` 伪装成 `AgentSnapshot`。
2. **无类型 RPC 路由与脆弱的 `RequestHint` 关联**：`Action` 混杂通用 `Request`/`RequestTo` 与十几种手工 JSON 拼装变体；`request_id` 在 `main.rs` 才生成，状态层被迫用 `queue_request_hint` + `params_key` 模糊认领；`in_flight_send_queued` 依赖 FIFO 顺序假设；响应/报错/断连清理散落 4 处大 `match`，漏一处就会永久卡 `pending`。
3. **集中式点击热区与快捷键映射漂移（已有真实 Bug）**：`UiLayout` 66 个字段 + `ClickKind` 90 个变体 + 6 处手工同步。`AppState::is_hovered` 手工白名单漏掉了 5 个后续新增 Modal（`CommandCenter` / `PermissionDetail` / `Rewind` / `Fork` / `GitDiff`）共 15 个 `ClickKind`，导致这些弹窗打开时 hover 恒为 `false`。
4. **120ms 无条件空转重绘与帧内重复计算**：`main.rs` 每 120ms 无条件 `sync_online_state` + `poll_*` + `needs_redraw = true`；每帧 `draw()` 重建 `synthetic_agents` 并多次重算 `sidebar_groups()`（`O(W * A log A)`）；`ui/file_tab.rs` 使用进程全局 `OnceLock<Mutex<...>>` 缓存，易造成测试隐式共享。
5. **高重复子系统与不对称多 Host 模型**：跨 Provider 模型选择器在 `NewAgentModal`、`BotEditor`、`BotAgentConfigEditor`、`ScheduleForm` 复制了 3–4 套（连搜索匹配规则都不一致）；`LOCAL_HOST_ID` 特判遍布全局，远端主机订阅 ID 与能力缓存未与本地统一抽象。
6. **编译粒度与安全遗留项**：单 binary crate 无边界且 `tokio` 开启 `full` 拖慢本机编译；`doc/security.md` 中 H2（远端允许 `ws://`）、L1（`--probe` 未过滤控制字符）、L3（daemon WS 未限单帧/消息大小）待修复。

---

## 2. 测试先行策略（防止重构改爆）

### 2.1 核心原则

1. **黑盒 Characterization Tests（行为锁定测试）先行**：每个阶段动手改生产代码前，先针对本阶段影响的行为补齐黑盒测试——只通过公开入口（`AppState` 方法、`ui::draw` + `TestBackend`、`ui::input::handle_key` / `handle_mouse`、`on_client_event`）断言可见状态、输出文本与发出的 `Action`，**不耦合将被删除的内部字段**（如 `request_hints`、`UiLayout` 散落字段）。
2. **双门禁验证**：每阶段结束必须在 `amd` 上全部通过：
   ```bash
   make -C /home/halida/sync/workspace/ait/ait-helper/scripts remote-cmd \
     DIR=ait-tui/.worktree/arch-refactor \
     CMD="cargo test && cargo clippy --all-targets -- -D warnings"
   ```
3. **测试数量只增不减**：每阶段记录 `cargo test` 通过数，禁止删除或 `#[ignore]` 已有回归测试（除非对应内部 API 已整体替代且由等价/更强的黑盒测试覆盖）。

### 2.2 重点补齐的 5 类盲区测试

| 类别 | 覆盖目标 | 对应风险阶段 |
|---|---|---|
| **RPC 路由与故障恢复** | 同 method 多 origin（`directory.suggestions`、`bot.get`、`agent.create`）、乱序 `agent.message.send`、local/remote 断连与 `on_request_send_failed` 后所有 `pending`/`loading` 清零 | M0, M3 |
| **分层点击与 Hover** | 重叠热区优先级（`×` vs Tab、Composer 按钮 vs Composer、Autocomplete vs Timeline、Modal 拦截底层）、全部 Modal（含此前失效的 5 个）hover 高亮与 120×36 / 80×24 渲染 | M0, M1 |
| **重绘门控纯函数** | `tick_needs_redraw` 在 idle / running spinner / connecting / signing-in / poll 产生 action / online watch 变更下的精确判定 | M2 |
| **共享组件与面板互斥** | 4 个左侧面板互斥开关与宽度（28%/36%）、`NewAgent` / `BotEditor` / `BotAgentConfigEditor` 多词过滤与缓存隔离、Bot/File/Agent Tab 切换与草稿保留 | M0, M4, M5 |
| **多主机与安全回归** | 远端 host 能力/特性/缓存隔离与断连清理、非 loopback `ws://` 拒绝、`--probe` 控制字符剥离、WS 消息上限配置 | M5, M7 |

---

## 3. 分阶段实施方案（M0–M7）

所有工作在独立 worktree `/home/halida/sync/workspace/ait/ait-tui/.worktree/arch-refactor`（分支 `refactor/architecture`）按序执行，每阶段完成后独立复核再进入下一阶段。

### M0：测试基线与黑盒行为锁定测试
- **目标**：验证现有 437 个测试 + clippy 在 `amd` 全绿；新建独立测试模块（如 `src/state/refactor_guard_tests.rs` 或对应模块 `#[cfg(test)]`）补齐核心黑盒 Characterization Tests，覆盖：
  1. RPC 同 method 多 origin 分发与 `RpcError` / `Disconnected` / `on_request_send_failed` 恢复；
  2. 点击重叠优先级（Tab `×`、Composer 控件、Modal 遮罩拦截底层）；
  3. 左侧栏 4 个面板（`TaskBoard` / `History` / `Schedules` / `BotDirectory`）互斥切换与关闭恢复；
  4. `NewAgent` / `BotEditor` / `BotAgentConfigEditor` 跨 Provider 模型搜索与选择主流程；
  5. 多主机（local + remote）列表合并、切换与 remote 断连清理。
- **验收**：仅增测试不改生产逻辑，`cargo test`（>437 passed）+ `clippy -D warnings` 全绿。

### M1：分层 `HitMap` 替换 `UiLayout` 冗余热区 + 修复 5 个 Modal Hover Bug
- **设计**：
  - 引入 `HitLayer { Base, Overlay, Modal }` 与 `HitMap { entries: Vec<(HitLayer, ClickTarget)> }`（支持 `push(layer, rect, kind)`、`hit_test(pos, has_modal)`、`hover_test(pos, has_modal)`）。
  - 渲染流程直接向 `HitMap` 注册热区（后注册或高层优先，明确优先级规则），移除 `UiLayout` 中仅用于中转拼装 `click_targets` 的冗余字段与 `build_click_targets` 大函数。
  - `AppState::is_hovered` 改为基于 `HitMap` 命中结果判断，彻底移除易漂移的 `modal_target` 手工白名单。
- **测试先行**：先为 `CommandCenter`、`PermissionDetail`、`Rewind`、`Fork`、`GitDiff` 5 个 Modal 写 hover 断言测试（改造前会暴露当前 bug），以及 120×36 / 80×24 下的点击热区回归测试。
- **验收**：全部原有 + 新增测试通过，5 个 Modal hover 生效，`UiLayout` 字段大幅精简。

### M2：消除 120ms 空转重绘 + `online` 事件驱动
- **设计**：
  - `online::Account` 暴露 `subscribe(&self) -> tokio::sync::watch::Receiver<Snapshot>`，接入 `main.rs` 的 `tokio::select!` 分支，仅在 snapshot 变化时同步。
  - 抽出纯函数 `AppState::has_active_animation(&self) -> bool` 与 `tick_needs_redraw(...)`：仅当存在可见动画（running/initializing agent、loading/signing-in 状态等）或 `poll_*` 产生状态变化/非空 `Action` 时置 `needs_redraw = true`，空闲时 0 重绘。
- **测试先行**：先为 `has_active_animation` 与 tick 重绘判定函数写全分支单测，以及 `online::Account` watch 变更通知测试。
- **验收**：空闲 tick 不触发重绘，运行态/登录态/轮询有结果时正常重绘，全量测试与 clippy 通过。

### M3：状态层生成 `RequestId` + 强类型 `PendingRequest`（移除 `RequestHint` 与 `in_flight_send_queued`）
- **设计**：
  - 状态层新增 `issue_rpc(host_id, method, params, kind: RequestKind) -> Action`，直接生成 UUID `request_id` 并在 `pending_requests: HashMap<String, PendingRequest>` 登记强类型 `RequestKind`（含原 `RequestOrigin` 变体、`SendMessage { queued: bool, agent_id }`、`RenameAgent`、`NewWorkspace`、`ArchiveWorkspace`、`Rewind`、`Fork` 等）。
  - `Action` 收敛纯 JSON 拼装变体为统一的 `Action::Rpc(RpcRequest { request_id, host_id, method, params })`（保留真正需要特殊宿主行为的 `Quit` / `UploadFile` / `Online*` / `CopyText` / `OpenExternalEditor`）。
  - 彻底删除 `RequestHint`、`request_hints`、`queue_request_hint`、`in_flight_send_queued` 与 `register_request` 启发式反推。
  - 统一 `fail_pending_request(pending: PendingRequest, err: String)`，供 `RpcError`、`on_request_send_failed`、`Disconnected` 共用。
- **测试先行**：先补乱序 `agent.message.send.request`（先发 queued 再发 normal、normal 先返回）、同 method 多 origin 并发、断连清理所有在途 `PendingRequest` 的单测。
- **验收**：`RequestHint` 与 `in_flight_send_queued` 彻底删除，全量测试与 clippy 通过。

### M4：互斥 `SidebarPanel` 枚举 + 抽离共享 `ModelSelector` 与 `ScrollState`
- **设计**：
  - 合并 `bot_directory` / `history_panel` / `schedules_panel` / `task_board_panel` 为 `pub sidebar_panel: SidebarPanel`（枚举：`Workspaces` / `TaskBoard(Box<TaskBoardModal>)` / `History(Box<HistoryModal>)` / `Schedules(Box<SchedulesModal>)` / `BotDirectory(BotDirectoryState)`），类型层面保证互斥。
  - 抽离共享 `ModelSelector`（状态 + 过滤 + 列表移动 + 跨 Provider 匹配），统一 `NewAgentModal`、`BotEditor`、`BotAgentConfigEditor`（统一多词大小写不敏感搜索）；抽离轻量 `ScrollState` / `ListState` helper 复用各面板与弹窗的滚动钳位逻辑。
- **测试先行**：补齐 4 面板互斥状态不变式测试、3 处模型选择器多词搜索/翻页/选中一致行为测试。
- **验收**：4 个并行 `Option` 字段移除，重复模型搜索逻辑收口，全量测试与 clippy 通过。

### M5：统一 `HostRegistry` + 派生视图修订号缓存 + 移除 `file_tab` 全局缓存
- **设计**：
  - 引入 `HostRegistry` / `HostState`：local 与每个 remote host 平权维护 `HostInfo`、`capabilities`、`features`、`agents_loaded`、`subscriptions` 与 provider/model/mode catalog 缓存，收口 `LOCAL_HOST_ID` 重复分支。
  - 引入 `directory_rev: u64`（在 workspace/agent/host 变更时递增），为 `sidebar_groups` 等高频派生视图增加轻量缓存，避免单帧内反复 `O(W * A log A)` 排序。
  - 引入 `RenderCaches` 结构体（挂在 UI/App 生命周期中），把 `src/ui/file_tab.rs` 的 `BASE_CACHE` / `SEARCH_CACHE` 从全局 `static OnceLock<Mutex<...>>` 迁入 `RenderCaches`（保留只读语法集 `SYNTAX_SET`/`THEME_SET` 为 `OnceLock`）。
- **测试先行**：补齐多主机独立能力/缓存隔离与断连清理测试、`directory_rev` 变更失效测试、`RenderCaches` 独立实例不互相污染测试。
- **验收**：`file_tab` 无可变全局缓存，多主机状态收口，全量测试与 clippy 通过。

### M6：垂直特性拆分与巨型文件瘦身
- **设计**：
  - 拆分 `src/state/mod.rs`（9,807 行）为职责清晰的子模块：`rpc_dispatch.rs`（或下沉到各特性模块）、`modals.rs`、`hosts.rs`、`tabs.rs`、`usage.rs`、`online.rs`、`drafts.rs` 等；`src/state/mod.rs` 仅保留核心 `AppState` 结构、导航框架与模块胶水（目标 prod < 2,500 行）。
  - 拆分 `src/ui/input.rs`（3,909 行）为 `input/mod.rs` + `input/mouse.rs` + `input/modal.rs` + `input/normal.rs` + `input/panels.rs`。
  - 拆分 `src/ui/modal.rs`（3,177 行）为 `modal/mod.rs` + 按弹窗拆分的子文件（`new_agent.rs`、`new_workspace.rs`、`online.rs`、`help.rs`、`picker.rs`、`rewind_fork.rs` 等）。
  - 将 `src/ui/mod.rs` 中 7,502 行测试按所属模块就近归位（如 `modal`、`bot`、`schedules`、`sidebar`），保持零测试删减。
- **验收**：单文件生产代码均控制在合理规模（核心文件 < 2,500 行），结构清晰，全量测试与 clippy 通过。

### M7：依赖精简与安全审查遗留项收口（H2 / L1 / L3）
- **设计**：
  - `Cargo.toml`：将 `tokio = { features = ["full"] }` 收紧为按需 features（`rt-multi-thread`, `macros`, `net`, `time`, `sync`, `io-util` 等，实测编译通过）。
  - 按 `doc/security.md` 修复：
    - **H2**：`config::normalize_url` 仅允许 loopback 使用 `ws://` / `http://`，非 loopback 强制 `wss://` / `https://`（明文 `ws://` 直接报错），同步更新 `readme.md` 远端连接示例；
    - **L1**：`--probe` 输出路径（`client::preview_item` / `probe`）剥离终端控制字符/转义序列；
    - **L3**：`client/mod.rs` 建连改用 `connect_async_with_config`，显式设置 `WebSocketConfig` 的 `max_message_size` / `max_frame_size` 上限。
- **测试先行**：先写 H2（远端 `ws://` 拒接、loopback `ws://` 放行、远端 `wss://` 放行）、L1（含 ANSI ESC/CSI 控制序列的 probe 摘要被安全过滤）、L3（配置值校验）回归测试。
- **验收**：`doc/security.md` H2/L1/L3 标为已修复；`amd` 上 `cargo test` + `cargo clippy --all-targets -- -D warnings` + `cargo build --release` 全绿。
