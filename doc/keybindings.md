# 按键系统设计

**结论**：ait-tui 采用"三层优先 + 单一入口"的按键模型。所有键盘、鼠标事件只在 `src/ui/input.rs` 中解释，转换成 `AppState` 变更或 `Vec<Action>` 交给主循环执行；按键处理不直接做网络 IO。分层优先级固定为：**全局 Ctrl 键 → Modal → Insert / Normal → 区域焦点**。新增按键必须按本文规范分配，并同步帮助面板与按键表。

## 1. 设计原则

1. **单一入口**：键盘（`handle_key`）与鼠标（`handle_mouse`）都只在 `src/ui/input.rs` 分派，其他地方不监听按键。
2. **按键只产出 Action**：需要访问 daemon 的操作通过返回 `Vec<Action>` 表达，由主循环发 RPC；纯本地状态（焦点、模式、折叠、选中）直接改 `AppState`。
3. **模式显式互斥**：Normal 导航、Insert 输入、Modal 弹窗三层不混用。Modal 是 `Option<Modal>` 叠加在 `InputMode` 之上，不修改 `mode`，关闭后回到原模式。
4. **全局键先行**：`Ctrl+Q/B/C/W` 在任何模式最前面判断，不受焦点与弹窗遮挡（`Ctrl+W` 例外，见下；`Ctrl+B` 在 Insert Composer 编辑态让位给行编辑，`Ctrl+K` 在 Insert Composer 编辑态让位给删至行尾，Normal/Modal 仍保持全局绑定）。
5. **Esc 永远可退**：Insert → Normal，Modal → 关闭弹窗。
6. **帮助与实现同源**：`?` 帮助面板（`src/ui/modal.rs` 的 `render_help`）与本文第 3 节按键表必须同步更新。帮助面板按界面区域分组（全局 / Normal / 顶部 Tab 栏 / 左侧 Sidebar / History / Schedules / 权限审批条 / 文件预览 / Timeline / Composer / Bot / 各弹窗），宽屏（内宽 ≥96）双栏、窄屏单栏顺序展示左栏与右栏全部内容（不丢栏），长行按当前列宽折行不截断关键键位；底部显示滚动位置与按键提示，支持 `j/k`/`↑↓`/`PgUp/PgDn`/`g/G`/`Home/End` 及滚轮滚动，矮终端 `PgUp/PgDn` 步长按可见行数收缩不跳行。弹窗底部单独分区展示「颜色图例」（空间不足时随内容滚动），不与快捷键分组混排：Agent 状态符号颜色（`AGENT_STATUS_LEGEND`：`! pending` 待审批 黄、`● running` 运行中 绿、`○ idle` 空闲/未知 灰、`◌ initializing` 初始化 黄、`✕ error` 出错 红、`· closed` 已关闭 深灰）与侧栏/Tab 同源，并标明 Tab 样式（选中 Tab 青底黑字；未选中 Tab 深色底 + 状态色）。

## 2. 状态与优先级链

### 2.1 状态定义

| 状态 | 位置 | 取值 |
|---|---|---|
| 输入模式 `InputMode` | `state/mod.rs` | `Normal`、`Insert` |
| 焦点 `Focus` | `state/mod.rs` | `Sidebar`、`Timeline`（仅 Normal 下有影响） |
| 弹窗 `Modal` | `state/mod.rs` | `Help`、`NewAgent(NewAgentModal)`、`Picker(PickerModal)` |
| 新建弹窗内焦点 `ModalFocus` | `state/mod.rs` | `Provider`、`Model`、`Prompt` |

### 2.2 键盘分派顺序（`handle_key`）

1. `Ctrl+Q`：无条件退出。
2. `Ctrl+B`：折叠/展开侧边栏；仅在 Insert Composer 编辑态（无 Modal、当前不是文件 Tab 且 Bot 处于 Chat）例外，交给 `Composer::apply_edit_key` 作光标左移。
3. `Ctrl+K`（无 Modal 或当前为 Command Center）：打开/关闭 Command Center；Insert Composer 编辑态例外，交给 `Composer::apply_edit_key` 作删至行尾（Normal 与 Modal 下的全局切换不变）。
4. `Ctrl+W`（仅 `modal.is_none()`）：关闭当前 Tab（统一入口）：Bot Tab 仅关闭视图（切回当前 Workspace 的 Agent Tab，不发 `bot.remove.request`）；根 Agent 归档；子 Agent 仅关闭 Tab 视图并切回父 Tab（含 Bot 的隐藏会话）；在 Insert 模式下同样生效（保留关闭 Tab，不绑定删词）。
5. `Ctrl+C`：当前 Agent 运行中则取消运行；否则退出（Modal 打开时同样生效）。
6. `modal.is_some()` → `handle_modal_key`，后续分派全部跳过；`Modal::Settings` 单独委托 `src/ui/input/settings.rs`（`Esc` 逐层退出、`,` 非搜索/编辑态关闭、`Tab` 宽屏切栏、`/` 搜索等）。
7. `InputMode::Insert` → `handle_insert_key`。
8. `InputMode::Normal` → `handle_normal_key`：先匹配与焦点无关的键，未命中再按 `state.focus` 分派侧边栏/时间线动作。
   - 左栏面板优先：焦点在 Sidebar 且 History / Schedules / Task Board 打开时，按键先交给对应 `handle_history_key` / `handle_schedules_key` / `handle_task_board_key`；Task Board 归档确认框显示时接管 Normal 按键（即使焦点在右侧），避免误触确认/取消之外的键。

### 2.3 鼠标分派顺序（`handle_mouse`）

- **滚轮**：Modal（Settings 按悬停区域滚动左栏/右栏/搜索/子层 3 行 / Help 滚动帮助内容 / Picker 选择移动 / NewAgent 按行命中移动 Provider 或 Model / Usage·Question·PermissionDetail·Rewind·GitDiff 滚动或移动 / 排队消息滚动 3 行）→ Tab 栏（切换 Tab，含 Bot Tab）→ 侧边栏（移动选中；History/Schedules/Task Board 列表移动选中、Schedules 详情/表单滚动）→ 滚动当前 Tab 内容（Bot Chat 对话或 Agent Timeline）3 行。
- **左键 `handle_left_click`**：
  1. Modal 打开时：Settings 委托 `handle_settings_click`（点击搜索框/分组/设置项/子层选项/确认条/重试；编辑态与确认态点击窗外不误关）；其余点击弹窗外关闭；Help 任意点击关闭；Picker 点行即选中并确认；NewAgent 点 provider/model 行或 prompt 区域切焦点。
  2. 待审批角标/允许/拒绝/下一个审批按钮。
  3. Composer 上的 Model / Thinking / Mode / Subagents 控件（打开对应 Picker）与右侧上下文窗口/费用指示（打开 `Modal::ContextUsage`）。
  4. Composer 区域（进入 Insert）。
  5. Tab 栏 `+`（新建 Agent）；Tab 关闭 `×`（统一关闭入口：根 Agent 归档；子 Agent 与 Bot Tab 仅关闭视图）；Tab 项（切到该 Tab 并聚焦内容区，含 Bot Tab）。
  6. Bot 会话框右上角 `[任务]` 与 `[设置]` 按钮（仅 Bot Chat 视图且主机支持时显示，分别打开 Bot Tickets 与 Bot 设置/Setup）。
  6.1 普通 Agent 会话框右上角 `[<agent id>]` 按钮：显示当前 Agent 的 ID（窄终端截断显示），hover 高亮并显示 `[Ctrl+Y]` 徽标，点击（或 Normal 下 `Ctrl+Y`）通过可靠剪贴板路径（本地 `wl-copy`/`xclip`/`xsel`/`pbcopy` → tmux `load-buffer -w` → OSC 52，失败在状态栏提示）复制完整 Agent ID 到剪贴板并在状态栏提示；Bot/文件 Tab 不显示。
  7. 侧栏顶部菜单按钮（工作区 / 任务 / 搜索 / 历史 / 计划 / Bot；点击工作区始终回到默认 Workspace 列表，其余打开任务看板/Command Center 或在左栏切换面板）、侧栏底栏 `[ , 设置 ]`（打开 Settings 弹窗）与左栏面板行（History 搜索/行、Schedules 行/运行记录、Task Board 搜索行/任务行；点击 Task Board 任务行直接打开对应 Agent Tab）。
  8. 对话文字中的文件链接（Timeline 与 Bot Chat 消息内的相对路径、`../` 越界相对路径、`~/` 用户主目录路径、外部绝对路径、`file://`、Markdown 链接目标、行内代码路径，支持 `:行号`/`:行号:列`/`:起-止`/`#L行号`）：链接文字蓝色下划线、hover 高亮，点击后在当前工作区打开或聚焦对应文件预览 Tab 并跳转到指定行。工作区内的相对/绝对路径仍以工作区 cwd 为 daemon scope；`~/` 以目标主机的 `~` 展开、外部绝对路径与 `../` 越出工作区时以目标主机 `/` 为 scope 路由到目标 host 的 daemon（`fs.explorer.request` / `fs.file.subscribe.request`），不读本机路径；`~/..` 等逃出 home 的路径在点击时提示，daemon 仍拒绝超出允许范围/共享范围、缺失文件、目录、过大文件与 daemon 状态文件，并在文件 Tab 错误卡片与状态栏显示具体原因；二进制/图片等在预览卡片提示不支持文本预览。
  9. 侧边栏头（切换分组模式）、分组行（折叠/展开）、Workspace 行（选中）。
  10. 时间线：工具调用行切换折叠，其他行选中。
- **中键**：点击 Tab 项关闭该 Tab（根 Agent 归档；子 Agent 与 Bot Tab 仅关闭视图；仅无 Modal 时）。

左键落到非输入区域时会把 `mode` 复位为 `Normal`，保证从 Insert 误点后回到导航态；侧栏底栏 `[ , 设置 ]` 例外：打开设置不修改 `InputMode`，关闭后恢复原模式与草稿。

- **悬停快捷键提示**：鼠标停在可点击目标上时，在目标下方（底部空间不足时移到上方，位置始终限制在终端内）显示浮动徽标 `[<键>]`；映射由 `ClickKind::shortcut_hint()` 集中提供（如 `工作区 → W`、`任务 → K`、`搜索 → /`、`历史 → Ctrl+H`、`计划 → S`、`Bot → B`、`Model → m`、`上下文 → C`、`关闭 Tab → Ctrl+W`、审批 → `y`/`d`/`p`/`Enter` 等），不显示 `j/k`、`h/l` 这类上下左右导航键及无键盘对应的纯鼠标目标，移开鼠标即消失；悬停 Composer 输入区本身不显示 `[i]` 徽标（避免遮挡输入文字），仅保留标题下划线 hover 高亮，点击仍进入 Insert。

## 3. 按键表（现状）

### 3.1 全局键（任何状态）

| 按键 | 动作 |
|---|---|
| `Ctrl+Q` | 退出 |
| `Ctrl+C` | 当前 Agent 运行中则取消运行；否则退出 |
| `Ctrl+B` | 折叠/展开侧边栏 |
| `Ctrl+K`（无其他弹窗或 Command Center 打开时；Insert Composer 编辑态除外） | 打开/关闭全局搜索与命令面板（Command Center）；Insert Composer 编辑态下为删除光标到行尾 |
| `Ctrl+H`（Normal 且无弹窗时） | 在左侧栏打开/关闭历史面板（History）；Insert Composer 编辑态下为 Backspace |
| `Ctrl+B`（Insert Composer 编辑态除外） | 折叠/展开侧边栏；Insert Composer 编辑态下为光标左移 |
| `Ctrl+W`（无弹窗时） | 关闭当前 Tab：Bot Tab 仅关闭视图（切回 Agent Tab，不发 `bot.remove`）；根 Agent 归档；子 Agent 仅关闭视图 |
| `Ctrl+,`（CSI-u 终端；非文本编辑态且无其他弹窗或当前为 Settings） | 打开/切换设置弹窗（Normal 可直接按 `,`） |

### 3.1.1 左侧栏顶部菜单行

左侧 Sidebar 顶部固定一行菜单：`工作区`、`任务`、`搜索`、`历史`、`计划`、`Bot`（同一行，青色高亮，当前激活的左栏面板按钮反色高亮；默认 Workspace 列表时 `工作区` 高亮，进入 Task Board / History / Schedules / Bot 目录时分别高亮对应按钮；侧栏较窄时自动切换为紧凑间距且不占额外空格，极窄宽度按顺序截断右侧菜单但保留全部菜单项的单行与前部热区）。鼠标点击 `工作区` 始终回到默认 Workspace 列表（清除当前左栏面板并聚焦侧栏），点击 `任务` 打开或切换左侧 Task Board 任务看板、点击 `搜索` 打开 Command Center 弹窗，或在左侧栏切换 History、Schedules、全局 Bot 目录（再次点击或按 `Esc` / `K` 恢复 Workspace 列表，右侧 Timeline/Composer 始终保持可见可交互）；在 Bot Tab 打开时同样可点击切换。`任务` 菜单固定在 `工作区` 与 `搜索` 之间，菜单行不随列表滚动，Task Board 与 History / Schedules / Bot 目录互斥。

### 3.2 Normal 模式

与焦点无关的键（先匹配）：

| 按键 | 动作 |
|---|---|
| `?` | 打开/关闭帮助 |
| `,` | 打开设置弹窗（`Modal::Settings`，宽屏双栏 / 窄屏单栏；弹窗内非搜索/编辑态按 `,` 关闭；保留原模式与草稿） |
| `/` | 打开全局搜索与命令面板（Command Center，等同 `Ctrl+K`） |
| `q` | 退出 |
| `i` / `a` | 进入 Insert（需已选中 Agent，否则状态栏提示 `No agent selected`） |
| `n` | 打开新建 Agent 弹窗 |
| `N` | 打开新建 Workspace 弹窗（Directory / Worktree） |
| `b` | 打开并跳转当前 Workspace 的 Bot Tab（追加在 Tab 栏末尾；重复按保持已有聊天/滚动/草稿并跳回；不覆盖 Tab 栏与侧边栏） |
| `W` | 回到默认 Workspace 工作区列表（关闭左栏 Task Board / History / Schedules / Bot 目录，展开并聚焦侧栏，模式回 Normal；等同于点击侧栏顶部 `工作区` 菜单；与各面板 `Esc`/再次点击返回一致，且不与 Insert 输入或弹窗冲突） |
| `B` | 在左侧栏切换全局 Bot 目录（替换 Workspace 列表，不覆盖右侧 Timeline/Composer；跨本机与在线主机列出所有 Workspace Bot，按最近对话/ticket 更新倒序，缺失/旧 daemon 回退稳定排序）；`j/k`、`PgUp/PgDn`、`g/G`、滚轮浏览，`Enter`/点击在右侧打开对应 Workspace 的 Bot Tab，`r` 刷新，`B`/`Esc`/`W` 返回 Workspace 列表 |
| `K` | 在左侧栏打开/切换任务看板（Task Board；替换 Workspace 列表，不覆盖右侧 Timeline/Composer；`K`/`Esc`/`W` 或再次点击 `任务` 返回 Workspace 列表；列表选择与动作键见 3.23，也可从 Command Center「打开任务看板（Task Board）」执行） |
| `A` | 打开归档当前 Workspace 的确认弹窗（需已选中真实 Workspace） |
| `x` | 取消当前运行中的 Agent（若当前 Agent 有自动继续预约则取消预约） |
| `e` / `E` | 额度上限卡片：按默认恢复时间自动继续 / 切换指定本地时间输入（仅当前 Agent 因额度耗尽暂停且卡片显示时，详见 3.27） |
| `y` / `d` | 有待审批权限时：普通权限同意/拒绝（按权限 `actions` 选动作，回退仅 `behavior`）；Question 表单类权限 `y` 打开答题弹窗、`d` 不直接拒绝并提示在弹窗内作答/忽略；无待审批且当前 Tab（Agent 或 Bot Chat）等待用户确认（非 running/initializing/error/failed/closed）时：直接快速回复 `yes, continue` / `no, deny`，无需按 `i` 进入输入且不改动草稿；Insert、Modal、Bot 子视图不触发 |
| `p` | 跳到下一个有待审批的 Agent（当前 Agent 有多条待审批时先在当前 Agent 内轮换） |
| `P` | 打开当前待审批权限的详情弹窗（`Modal::PermissionDetail`；若当前为 Question 类权限则直接打开 `Modal::Question`） |
| `r` | 刷新列表与当前 Timeline |
| `v` | 切换 Timeline / Bot Chat 视图：`全部`（默认）/ `对话`（只显示对话与关键事件，过程条目折叠为一行占位）；当前模式显示在会话框标题 |
| `o` | 打开在线服务弹窗（浏览器登录 / 账号与在线主机 / 退出登录） |
| `u` | 打开 Usage 弹窗（额度窗口 / 余额 / Token 用量历史） |
| `D` | 打开当前 Workspace 的只读 Git Changes / Diff 查看器（分支/ahead/behind/dirty 摘要、文件列表、Unified Diff、比较模式切换与刷新） |
| `S` | 在左侧栏打开/切换 Schedules 计划面板（替换 Workspace 列表而不覆盖右侧 Timeline/Composer；跨主机计划列表 / 详情与运行记录 / 暂停恢复、立即运行、删除、新建与编辑；`S`/`Esc`/`W` 返回 Workspace 列表） |
| `f` | 打开 Share File 弹窗（生成本地传输命令，把本地文件传到本机附加到当前对话）；Bot Tab 下不打开弹窗，状态栏提示协议暂不支持附件并改用 `@` 引用工作区文件 |
| `s` | 切换侧边栏分组（Status / Project / Host）；Host 模式按主机分组显示全部主机（本机 + 已登录在线服务）的 Workspace |
| `m` / `t` / `M` | 打开当前 Agent 的 Model / Thinking / Mode 选择器；Bot Chat 下 `m` 打开 Bot 模型编辑，Thinking 通过点击 Composer 底栏 `Thinking` 控件切换（`bot.update.request`，由 `BotExecution.thinking` 生效；底栏在模型有 thinking 选项时显示 `Thinking: default ▾`），`M` 提示 `Bot 权限由 Bot 设置管理，不支持切换 provider Mode`；Bot Chat 下 Normal `t`/`T` 保留 Bot Tickets |
| `c` | 打开当前 Tab 的子 Agent 列表（`PickerKind::Subagent`，Agent 与 Bot Tab 同一入口）；Bot Tab 下列出 Bot 内置对话的隐藏会话 `sessionAgentId`（首个已开始回合后出现一行 `Bot session`）；无子 Agent 时状态栏提示 `No subagents for current agent` |
| `Ctrl+Y` | 复制当前 Agent 的完整 ID 到剪贴板（可靠剪贴板路径：本地 `wl-copy`/`xclip`/`xsel`/`pbcopy` → tmux `load-buffer -w` → OSC 52，失败在状态栏提示可操作原因；同点击会话框右上角 `[<agent id>]` 按钮）；Bot Tab 复制当前 Bot 隐藏会话的 `sessionAgentId`（`Bot 会话 ID 已复制到剪贴板: <id>`；会话尚未启动时提示 `Bot 会话尚未启动，暂无可复制的 Agent ID`）；文件 Tab 不触发 |
| `Y` | 复制当前选中的 Assistant / Bot 回复原始 Markdown 文本到剪贴板（不含角色标题/时间/格式，与 ait 复制回合一致；Bot 多条消息以空行连接；未选中或选中非 Assistant 时状态栏提示；文件 Tab 不触发） |
| `C` | 打开当前 Agent 的上下文窗口与费用详情弹窗（`Modal::ContextUsage`；与 `u` 账号级 Provider Usage 额度弹窗区分，无选中 Agent 时提示 `No agent selected`） |
| `Q` | 打开当前 Agent / Bot Chat 的只读排队消息详情弹窗（`Modal::QueuedMessages`；与点击会话框底边 `Message queued [Q]` 提示共用入口；文件 Tab 提示不支持，无选中 Agent 提示 `No agent selected`；Insert 模式下 `Q` 作为输入字符） |
| `h` / `l`（`H` / `L` 亦兼容） | 在当前 Workspace 的可见 Tabs（含 Bot Tab）间循环切换 |
| `Alt+h` / `Alt+l`（或 `Alt+←/→`） | 左/右移动当前 Agent Tab；顺序在当前会话内按 Workspace 保持（`workspace_tab_order`），不受 Agent 更新时间影响 |
| `R` | 重命名当前对象：焦点在 Sidebar 时重命名当前 Workspace，否则重命名当前 Agent Tab（Bot Tab 为重置确认，打开 Rename 弹窗） |
| `1`–`9` | 跳到第 N 个可见 Tab（Agent Tabs 与 Bot Tab 共用同一序列） |
| `Tab` / `Shift+Tab` | 在 Sidebar 与 Timeline 之间切焦点 |
| `[` / `]` | 选择上一条/下一条 Timeline / Bot Chat 可见逻辑条目（Bot Chat 含折叠段，自动滚动视口保持选中可见） |
| `z` | 对当前选中的 `user_message` 打开 Rewind 回退弹窗（需主机支持 `agent.rewind.request` 且 Agent 具备 `supportsRewindConversation`/`Files`/`Both` 至少一项；也可点击选中用户消息标题行右侧 `[z 回退]` 按钮；旧 daemon 或无能力时隐藏入口） |
| `F` | 对当前选中的 Assistant 消息（需带 `messageId`、所在主机握手支持 `agent.fork_context.request`）复用新建 Agent 弹窗的 Fork 模式（选当前工作区 Ait Agent 与 Model）；也可点击选中 Assistant 消息标题行右侧 `[F 分叉]` 按钮；旧 daemon 或无能力时隐藏入口并提示 |

普通 Agent Timeline 中每条 Assistant 回复标题行右侧都有可点击/hover 高亮的 `[复制]` 按钮（位于本地结束时间/耗时左侧；`Y` 复制当前选中回复），点击复制该条回复的原始 Markdown 文本并提示；每条已完成的 Assistant 回合还在标题行右侧显示本地结束时间 `HH:MM` 与耗时（如 `7s · 10:00`；耗时按 ait `deriveStreamTurnTiming` 语义从回合 `user_message` 到该回合最后一条时间戳计算，运行中的未完成回合不显示结束时间）。窄终端先去掉耗时，再隐藏时间与 `[F 分叉]` 徽标，仅保留 `[复制]`（极窄放不下时隐藏），不挤占正文；缺少/非法时间戳时安全隐藏时间，`[复制]` 仍可用。Bot Chat 回复标题行同样在时间左侧提供 `[复制]`。

普通 Agent 会话框右上角显示当前 Agent ID `[<agent id>]`（窄终端截断显示可见部分，hover 高亮并显示 `[Ctrl+Y]` 徽标），点击或 Normal 下 `Ctrl+Y` 通过可靠剪贴板路径复制**完整** Agent ID 到剪贴板并更新状态栏（失败提示可操作原因）；Bot Chat 与文件 Tab 不显示该按钮（Bot Chat 仍可用 `Ctrl+Y` 复制隐藏会话 `sessionAgentId`）。

子 Agent Tab 策略：
- 只要 Agent 带 `parent_agent_id`（普通 Agent 的子 Agent 或 Bot 会话创建的子 Agent，无论同 Workspace、跨 Workspace、父 Agent 不在列表还是 Working directory 未匹配到 Workspace），默认都不在 Tab 栏占位，也不会被自动选中；只有没有父 Agent 的根 Agent 默认占 Tab。侧边栏状态与 Agent 计数仍包含隐藏子 Agent（running / pending permission 会反映到 Workspace 状态分组）。
- 入口：当前 Tab（Agent 或 Bot Chat）有子 Agent 时，共用 Composer 底部边框出现可点击/hover 下划线的 `Subagents: N (X running) ▾` 控件（有 pending 权限黄色、有 running 绿色、否则青色），点击或按 `c` 打开 `Subagents (N)` 列表；列表项显示状态符号、标题、`[status · provider]`，已打开为 Tab 标 `[open]`，有 pending 权限标 `[!]`。Bot Tab 与 Agent Tab 共用同一套 Tab/AgentSnapshot 模型、Composer、控件、列表与选中逻辑；Bot Tab 唯一的数据适配层是 `AppState::synthetic_agents`：为每个打开的 Bot 合成一个 `bot-tab:<workspace>` Tab 的 AgentSnapshot，并把 `bot.conversation.*` 返回的隐藏会话 `sessionAgentId` 合成为该 Tab 的子 Agent（标题 `Bot session`），只有当前 generation 出现非 `queued` 回合后才显示（与 `ait` 的 BotSessionTrack 一致）；running/idle 取当前是否有待处理回合。该隐藏会话与 Bot 会话创建的子 Agent 默认不在 Tab 栏占位，打开后沿用普通子 Agent Tab 的 `↳ ` 前缀与关闭逻辑。
- 从列表选中后该子 Agent 加入 `open_subagent_tabs`（跨 Workspace 自动切过去）并显示为带 `↳ ` 前缀的 Tab；通过待审批跳转（`p` / PendingBadge）落到子 Agent 时也会自动加入。除此之外没有自动新建/展示子 Agent Tab 的路径。
- 关闭子 Agent Tab（`Ctrl+W`、Tab `×` 或中键）只从 `open_subagent_tabs` 移除并切回父 Agent（父 Agent 不在则切到同 Workspace 其他 Tab 或置空；关闭从 Bot Tab 打开的隐藏会话 Tab 时切回 Bot Tab），不发 `agent.archive.request`；关闭根 Agent Tab 仍走归档。Bot 对话重置轮换 `sessionAgentId` 或移除 Bot 时，退役会话（含隐藏会话本身）的子 Agent Tab 仅关闭视图。

按焦点分派：

| 焦点 | 按键 | 动作 |
|---|---|---|
| Sidebar | `j` / `↓`、`k` / `↑` | 下/上移动选中 |
| Sidebar | `PgDn` / `PgUp` | 向下/向上翻页移动选中（10 项，首尾 clamp） |
| Sidebar | `Enter` | 聚焦 Timeline |
| Sidebar | `R` | 重命名当前 Workspace（打开 Rename Workspace 弹窗，预填 `display_name`） |
| Timeline | `j` / `↓`、`k` / `↑` | 向下/向上滚动 1 行 |
| Timeline | `PgDn` / `PgUp` | 翻页（Timeline/Bot Chat 按可见高度，文件 Tab 按视口高度） |
| Timeline | `g` / `Home`、`G` / `End` | 跳到顶 / 底 |
| Timeline | `Enter` / `Space` | 未显式选中 Timeline / Bot Chat 条目且当前有待审批权限时，`Enter` 打开权限详情弹窗（Question 打开答题弹窗）；已选中条目时 `Enter` 与 `Space` 折叠/展开选中工具调用或过程折叠段（Bot Chat 选中折叠段时 `Space` 展开/收起，否则 `Space` 仍暂停/恢复 Bot） |
| 任意可聚焦面板 | 边框与标题 | 聚焦框使用 `Thick` 粗框（`┏━┓┃┗━┛`）+ `LightCyan` BOLD + 反色 Cyan 标题；未聚焦保持 `Plain` 细框 + `DarkGray` + `Gray` 标题；Insert 模式激活的 Composer 使用 `Thick` + `LightGreen` BOLD + 反色 Green 标题，且 Sidebar / Timeline 同时降为未聚焦（单一视觉焦点） |

所有可上下滚动的视图与弹窗统一支持 `PageUp` / `PageDown`（带 Shift 等修饰同样按 `PageUp`/`PageDown` 处理）：列表/选择类视图每次移动一页（固定 10 项，首尾 clamp，不回绕），内容滚动类视图翻一页（固定 10 行或按当前可见高度），`j`/`k` 的原有行为保持不变。覆盖：Timeline、Bot Chat/Settings/Tickets/TicketDetail/Setup/Memory、Sidebar Workspace 列表、Bot 目录、History、Schedules（列表/详情/表单）、Task Board（列表）、文件预览 Tab、Git Changes / Diff 弹窗、Help、Command Center、Usage、Picker、New Agent（Provider/Model/Search）、Question（Options/TextInput）、Rewind、Fork、Online 弹窗、Settings（分组/详情/搜索/子层）。

### 3.3 Insert 模式（Composer）

| 按键 | 动作 |
|---|---|
| `Enter` | 补全弹窗有候选项时应用当前选中项；否则发送当前草稿（空消息不发送） |
| `Tab` | 补全弹窗有候选项时应用当前选中项；草稿为空且存在提示建议（`promptSuggestion`）时填入建议文本 |
| `/`（行首或空白后） | 弹出当前 Agent 或 Bot Chat（优先 `sessionAgentId`，否则按 Bot 执行配置 `draftConfig`）的斜杠命令候选（接入 `agent.commands.list.request`，行首展示全部可见命令，行内仅展示 `skill`；主机不支持时静默降级不弹窗） |
| `@` | 弹出当前工作区文件/目录引用建议（Agent Tab 与 Bot Chat 均可用，接入 `directory.suggestions.request`，含文件与目录、防抖 `limit 50`、按主机路由；选中后插入 `@相对路径 `，含空格路径自动加引号；主机不支持或无 cwd 时静默降级） |
| 补全弹窗：`↑` / `↓`、滚轮 | 在候选项间上下移动选择（不影响底部 Timeline 滚动） |
| 补全弹窗：点击行 | 直接选中并应用该候选项（保持在 Insert 模式） |
| `Ctrl+J` | 当前 Agent 运行中时暂存/排队到下一轮（`activeTurnBehavior: "queue"`，不打断当前轮）；空闲时等同发送。排队后底部边框左侧显示可点击的 `Message queued [Q]`（hover 高亮并显示 `[Q]`），点击或 Normal 按 `Q` 查看排队详情（不改输入/发送行为；Insert 模式下 `Q` 仍为文本） |
| `Alt+Enter` | 在当前光标处插入换行（不发送），**无需任何 tmux/终端配置**（默认 foot + tmux `extended-keys off` 送达 `ESC CR`，解析为 `Enter+ALT`）；`Shift+Enter` 仅在终端与 tmux 都以 CSI-u 区分修饰键时作为可选兼容绑定生效，普通 tmux 会将其合并为 `Enter`（发送），不要依赖 |
| `Esc` | 补全弹窗打开时先取消弹窗并留在 Insert 模式；弹窗未打开时回到 Normal |
| 普通字符、`Backspace`、`Delete` | 文本编辑（`Composer::apply_edit_key`） |
| 终端粘贴（Bracketed paste，如 `Cmd+V` / `Ctrl+Shift+V`，tmux 会转发） | 在光标处插入多行文本，换行保留且不触发发送；仅 Insert 模式有效，Normal 下粘贴只提示按 `i` 进入输入 |
| `←/→` | 光标左 / 右移动一字符 |
| `↑/↓` | 光标上 / 下移动一行，保持显示列（宽字符按宽度计算，超出行尾则截到行尾） |
| `Ctrl+←/→`、`Alt+←/→`、`Alt+B` / `Alt+F` | 光标按词左 / 右移动（非空白字符算一个词；tmux 下请用 `Ctrl+←/→`） |
| `Home` / `End`、`Ctrl+A` / `Ctrl+E` | 光标移到当前行首 / 行尾 |
| `Ctrl+Home` / `Ctrl+End` | 光标移到全文开头 / 结尾 |
| `Ctrl+B` / `Ctrl+F` | 光标左 / 右移动一字符（readline/emacs 语义；边界无操作）。Insert Composer 编辑态下优先作行编辑，不再折叠侧边栏；Normal/Modal 下 `Ctrl+B` 仍折叠/展开侧边栏 |
| `Ctrl+K` | 删除光标到当前行尾（readline kill-line；光标在行尾时删除换行符与下一行合并，文末/空文本无操作）。Insert Composer 编辑态下不再打开 Command Center（Normal/Modal 仍用 `Ctrl+K` / `/`） |
| `Ctrl+D` | 删除光标处字符（宽字符整字删除；文末/空文本无操作，不当 EOF 退出；Question 表单中的 `Ctrl+D` 仍为 Dismiss） |
| `Ctrl+H` | 删除光标前一个字符（Backspace；Insert Composer 中不再触发 History，Normal 无弹窗时 `Ctrl+H` 仍切换历史面板） |
| `Ctrl+U` | 清空草稿（连同已附加文件一并清空） |
| `Ctrl+W` | **保留既有全局绑定**：关闭当前 Tab/归档（Insert 模式下同样生效），不作为删词；`Ctrl+P` / `Ctrl+N` 不绑定（留给终端/复用层） |
| `Alt+Backspace` | 移除最后一个附件文件（无附件时仅在状态栏提示） |

**Alt+Enter 换行与终端协议**：Insert 下 `Alt+Enter` 是默认换行绑定，只在光标处插入 `\n`、保留其他行且不触发发送，不需要修改 tmux 或终端配置：默认 foot + tmux 3.8 `extended-keys off`（`extended-keys-format xterm`）将 Alt+Enter 以 `ESC CR`（`1b 0d`）送达 Composer，crossterm 解析为 `Enter+ALT`；Kitty 协议终端（如 foot 启用键盘增强时发送 `CSI 13;3u`）同样解析为 `Enter+ALT`。`ait-tui` 仍保留已有键盘协议协商：启动时总是写 Kitty 键盘增强请求（`PushKeyboardEnhancementFlags(DISAMBIGUATE_ESCAPE_CODES)`，即 `CSI > 1u`，退出/暂停外部编辑器时恢复），并在 tmux 已配置 `set -s extended-keys on`（或 `always`）且 `set -s extended-keys-format csi-u` 时额外请求 xterm `modifyOtherKeys` 模式 2（`CSI > 4;2m`，退出时 `CSI > 4;0m`）让 tmux 以 CSI-u 转发修饰键；其他 tmux 配置（如默认 `extended-keys off` 或 `xterm` 格式，crossterm 0.28 不解析 `CSI 27;mod;code~`）会跳过 `modifyOtherKeys` 请求以免丢失 `Ctrl+J`/`Alt+Enter` 等按键。`Shift+Enter` 仅在终端与 tmux 均以 CSI-u 上报时（`CSI 13;2u`）作为可选兼容绑定继续插入换行；普通 tmux 默认会把它合并为 `Enter`（发送），无需为此启用 `extended-keys`，统一使用 `Alt+Enter` 换行即可。`Ctrl+J` 仍为暂存/发送，`Ctrl+Enter` 仍按普通 Enter 发送。

上述移动/编辑键同样适用于复用了 `Composer::apply_edit_key` 的弹窗输入框（新建 Agent Prompt、重命名、新建 Workspace、在线服务 URL、计划新建/编辑表单等）；其中被全局抢占的 `Ctrl+B` 在弹窗/非 Insert 上下文仍保持原全局行为，Command Center 查询框中 `Ctrl+K` 仍关闭弹窗。

### 3.4 Modal — Help

按界面区域分组展示当前全部 Normal / Insert / Modal / Bot / 左栏面板键位与颜色图例；宽屏（内宽 ≥96）双栏，窄屏单栏顺序展示全部内容不丢栏；长行自动折行。底部边框显示当前位置/总行数与滚动/关闭提示。

| 按键 | 动作 |
|---|---|
| `Esc` / `?` / `q` / `Enter` | 关闭帮助 |
| `j` / `k`、`↑` / `↓` | 向下/向上滚动 1 行（双栏同步） |
| `PgDn` / `PgUp` | 向下/向上翻页（最多 10 行，矮终端按可见正文行数收缩，首尾 clamp；双栏同步） |
| `g` / `Home`、`G` / `End` | 跳到帮助顶部 / 底部 |
| 鼠标滚轮 | 向下/向上滚动 3 行 |
| 鼠标左键点击 | 关闭帮助（任意位置） |
| 其他 | 忽略 |

### 3.5 Modal — Picker（Model / Thinking / Mode / Subagent 选择器）

| 按键 | 动作 |
|---|---|
| `Esc` | 关闭 |
| `Enter` | 确认当前项并关闭 |
| `↑` / `↓` | 上/下移动选中 |
| `j` / `k`（仅 Subagent 列表） | 上/下移动选中（作为导航，不进入过滤串）；Model / Thinking / Mode 中仍作为过滤字符 |
| `PgDn` / `PgUp` | 向下/向上翻页移动选中（10 项，首尾 clamp） |
| `Backspace` | 删除过滤字符 |
| 非 Ctrl/Alt 可见字符 | 追加到过滤串并重置选中到第 0 项 |

`m` / `t` / `M` 分别打开 Model / Thinking / Mode 选择器；`c` 或点击 Composer 的 Subagents 控件打开 `PickerKind::Subagent`。Subagent 列表支持上述全部交互（搜索过滤、`↑`/`↓`/`j`/`k` 上下选择、滚轮、hover、点击或 Enter 确认、Esc 关闭），确认后调用 `AppState::open_subagent` 打开并选中该子 Agent Tab。

### 3.6 Modal — Online Service（在线服务）

| 按键 | 动作 |
|---|---|
| `Esc` | 关闭弹窗（自定义地址输入中返回选项；已登录状态退出弹窗） |
| 未登录：`↑` / `↓`、`j` / `k` | 切换入口（自动 / 中国大陆 / 海外 / 自定义地址） |
| 未登录：`Tab` / `Shift+Tab` | 切换本地浏览器回调 / 远程粘贴回调地址登录模式（SSH、tmux 默认自动选远程） |
| 未登录：`e` | 编辑自定义服务地址（已保存的自定义地址可直接 Enter 登录） |
| 未登录：`Enter` | 登录当前入口；未保存地址的自定义项进入 URL 输入；服务入口会保存到 `~/.config/ait-tui/online.json` |
| 自定义地址：`Enter` / `Esc` | 提交服务地址 / 返回入口选择 |
| 登录中：`Ctrl+Y` | 通过可靠剪贴板路径复制登录 URL 到剪贴板（URL 生成时也会自动复制；失败时状态栏提示并保留 `~/.config/ait-tui/login-url.txt` 兜底） |
| 远程登录：粘贴/输入回调 URL 后 `Enter` | 提交浏览器地址栏中带 `code`、`state` 的重定向 URL |
| 已登录/等待回调：`x` / `Ctrl+X` | 取消登录或退出登录（清除本地登录状态） |
| `PgDn` / `PgUp` | 向下/向上滚动在线服务内容（登录后主机列表/长 URL，10 行，首尾 clamp） |

### 3.7 Modal — NewAgent（新建 Agent；Fork 复用）

打开时默认沿用上次选中的 Agent 的 provider/model（有模型缓存时立即带出），并默认聚焦 Search（模型搜索）；provider/model 列表仍在后台加载，加载完成前也可直接提交。Fork（`F` 或点击 `[F 分叉]`）复用本弹窗：标题变为 `New Agent · Fork`，顶部展示分叉来源/预览与新 Tab 标题；Provider 区改为当前工作区的 Ait Agent 目录（默认源 Agent，可选 `guru` 等，按工作区过滤排除归档/Bot/合成 Tab），选择后沿用其 `provider/cwd/modeId/thinkingOptionId/model/workspaceId` 并按其 provider 刷新模型目录（命中 `BotCatalogCache`/`provider_models_cache` 直接显示并后台刷新，可再覆盖 Model）；分叉模式隐藏 Prompt 区，`Ctrl+S` 提交后立即关闭弹窗，先发 `agent.fork_context.request` 取 `chat_history`，成功后再发 `agent.create.request`，新 Agent 的下一条消息附带该上下文；校验目标 Agent/provider 与模型不可用时在弹窗内报错。

| 按键 | 动作 |
|---|---|
| `Esc` | 关闭弹窗（分叉为取消，不创建） |
| `Ctrl+S` / `Ctrl+Enter` / `Alt+Enter` | 提交（任意焦点下优先判断）；普通新建校验通过后立即关闭弹窗并创建/选中新 Agent 占位 Tab 等待启动完成，后台创建返回后自动绑定真实 Agent（若已切走则不抢焦点，失败则回收占位 Tab 并通过状态栏报错）；Fork 提交后同样立即关闭弹窗并进入占位 Tab，先取分叉上下文再创建分叉 Agent（失败/断连回收占位 Tab 并通过状态栏报错） |
| `Tab` / `Shift+Tab` | 普通新建：Provider → Model → Search → Prompt；Fork：目标 Ait Agent → Model → Search（跳过 Prompt） |
| Provider/目标 Agent 焦点：`↑`/`k`、`↓`/`j`（Fork 列表同） | 普通新建切换 Provider 并拉取模型列表；Fork 切换工作区 Ait Agent 并按其 provider/cwd 拉取模型列表 |
| Provider/目标 Agent 焦点：`PgDn` / `PgUp` | 向下/向上翻页移动（10 项，首尾 clamp；Fork 为 Ait Agent 列表） |
| Provider/目标 Agent 焦点：`Enter` | 进入 Model 焦点 |
| Model 焦点：`↑`/`k`、`↓`/`j` | 切换模型（分叉即在目标 Agent 默认模型上覆盖） |
| Model 焦点：`PgDn` / `PgUp` | 向下/向上翻页移动 Model（10 项，首尾 clamp） |
| Model 焦点：`Enter` | 普通新建进入 Prompt 焦点；Fork 进入 Search 焦点 |
| Search 焦点：字符 / `Backspace` / 粘贴 | 按模型名（provider、id、label，忽略大小写）过滤模型列表（普通新建跨全部可用 provider，Fork 限当前目标 Agent provider） |
| Search 焦点：`↑` / `↓`、滚轮 | 在匹配结果中移动选中（结果行显示 `[provider] model`） |
| Search 焦点：`PgDn` / `PgUp` | 向下/向上翻页移动匹配结果（10 项，首尾 clamp） |
| Search 焦点：`Enter` / 点击结果 | 选中该模型：普通新建切到对应 provider + model 并进入 Prompt；Fork 保留目标 Agent 并回到 Model 焦点 |
| Prompt 焦点（仅普通新建） | `Enter` 换行；其他编辑键走 `Composer::apply_edit_key` |
| 鼠标 | 点击字段/搜索行/Provider(或目标 Agent)/Model 行；滚轮按所在区域移动选择；点击弹窗外关闭（分叉同取消） |

### 3.8 Modal — Rename Tab / Workspace（重命名当前对象）

主区焦点按 `R`（或 Command Center「重命名当前 Agent Tab」）打开 Rename Tab，预填当前 Agent 的 `title`（为空则留空），提交调用 `agent.update.request`（`agentId` + `name`，该能力在 `CAPABILITIES` 中协商）；侧栏焦点按 `R`（或 Command Center「重命名当前 Workspace」）打开 Rename Workspace，预填当前 Workspace 的 `display_name`，提交按 `host_for_workspace` 路由调用 `workspace.title.set.request`（`workspaceId` + `title`，握手 `CAPABILITIES` 已声明）。等待响应期间忽略按键；成功后更新本地标题并关闭弹窗，失败时在弹窗内显示错误。

| 按键 | 动作 |
|---|---|
| `Enter` | 提交新标题（空名提示 `Tab name cannot be empty`） |
| `Esc` | 取消并关闭弹窗 |
| 编辑键 | 走 `Composer::apply_edit_key`（单行输入，不支持换行） |

### 3.9 Modal — New Workspace（新建 Workspace）

Normal 下按 `N` 打开。默认类型为 `Directory` 并预填当前 Workspace 目录（没有时预填当前 Agent 的 cwd），直接提交调用 `workspace.create.request`（`source = { kind: "directory", path }`，`title` 可选）。`Host` 字段在 `Kind` 之前，打开时含本机与全部在线主机、默认选中当前 Workspace 所属主机；提交时按所选主机路由（本机走直连，其余走 Hub session），所选主机已离线则报错不提交。远程主机的 Path 按其自身文件系统解释，需填该主机上的路径。

切换到 `Worktree` 后：
- `Action = Branch off`：`source = { kind: "worktree", cwd, action: "branch-off", branchName?, baseBranch? }`，`New branch` 留空由 daemon 生成分支名，`Base` 留空使用默认分支。
- `Action = Checkout`：`source = { kind: "worktree", cwd, action: "checkout", refName }`，`Branch` 必填。

请求带 `idempotencyKey`；成功后新 Workspace 加入侧边栏并自动选中，弹窗关闭；失败（含 RPC 错误）保留弹窗、显示错误并刷新幂等键以便重试。

| 按键 | 动作 |
|---|---|
| `Tab` / `Shift+Tab`、`↑` / `↓` | 在 Host / Kind / Path / Action / Branch / Base / Title 间切换焦点（跳过当前类型不适用字段） |
| `←` / `→`、`Space`、`Enter` | 焦点在 Host 时切换主机（`←` 上一个、其余下一个，循环）；在 Kind 或 Action 时切换选项 |
| 文本编辑键 / 粘贴 | 编辑当前文本字段（`Composer::apply_edit_key`）；Host/Kind/Action 为切换字段不接收粘贴；`Ctrl+A/E/U` 同样可用 |
| `Enter` | 文本字段上切到下一字段；最后一个字段上直接创建；**Directory Path 建议列表有候选时改为应用所选目录**（追加 `/` 并继续列出其子目录） |
| `Ctrl+N` / `Ctrl+P`、`PgUp` / `PgDn`、滚轮 | Directory Path 字段移动/翻页选择目录建议（`↑`/`↓` 仍切字段，不冲突）；点击建议行或 `Enter` 应用并进入下一层刷新 |
| `Ctrl+S` / `Ctrl+Enter` / `Alt+Enter` | 提交创建（仍走原 `workspace.create.request` 校验/幂等键/错误保留弹窗） |
| `Esc` | 取消并关闭弹窗（清理未返回建议/列表状态） |

**Directory Path 目录建议**：当 `Kind = Directory` 且焦点在 `Path` 输入时，向所选 Host 发 `directory.suggestions.request`（`includeFiles: false`、`includeDirectories: true`、`limit: 50`，防抖 1 tick；daemon 侧 `cwd` 决定搜索根，`query` 以 `/` 结尾/为空时只列直接子目录，fuzzy 匹配结果由 daemon 排序）。打开弹窗若预填当前目录路径，先把它当作目录直接列出其子目录（`cwd = 路径/`、`query = 空`），编辑 Path 后改为拆分父目录与末尾查询补全（`cwd = 父目录前缀`、`query = 末尾匹配`）。建议行显示可辨识目录名与完整路径（窄屏截断仍保留名称），仅列目录不列文件；响应按 Host、当前路径与单调 generation 路由，输入/切换 Host/Kind/关闭弹窗后旧响应丢弃，不阻塞输入与原有编辑/粘贴/方向键。鼠标点击或 `Enter` 应用后在路径末尾保留/追加 `/` 并以该目录为父目录刷新下一层；`Ctrl+N/P` 与 `PgUp/PgDn`/滚轮移动选中且保持可见（最多 8 行后滚动）。空路径不请求并清空建议；不存在的目录/无匹配显示 `No matching directories`；无权限/daemon 错误/主机离线/旧 daemon 缺少 `directory.suggestions.request` 能力时优雅降级为纯文本输入并显示提示，提交仍可用（提交前校验/路由/幂等键不变）。

### 3.10 Workspace Bot Tab

每个 Workspace 至多一个 Bot 单例 Tab（与 `ait` `panel-manifest.ts` 的 `kind: "bot", singleton: true, showCloseButton: true` 一致）。Bot Tab 与普通 Agent Tab 统一：`AppState::synthetic_agents` 把每个打开的 Bot 适配为 `bot-tab:<workspace>` 的 AgentSnapshot，`selected_agent`、Tab 栏、`h/l`/`1-9`/`Alt+h/l`、Composer、子 Agent、草稿隔离、点击/中键/`Ctrl+W` 关闭都走同一条 Agent Tab 路径；Bot Chat 渲染复用同一套右侧布局（内容区 + 权限条 + 共享 Composer），Bot 只保留对话/设置数据适配层与 Settings/Setup/MemoryEdit/Confirm 子视图。Normal 下按 `b` 打开并跳转当前 Workspace 的 Bot Tab：已打开时保留聊天记录、滚动位置和统一 Composer 草稿并直接跳回（未加载成功时触发一次刷新）；首次打开时在 Tab 栏按统一 Tab 列表追加 Bot Tab，按所属主机路由 `bot.get.request`，主机未声明 Bot 核心能力时显示不支持提示。Tab 栏始终保留，右侧 Tab 栏下方渲染 Bot Chat（共享布局）或 Bot 子视图。`Ctrl+W`、点击 Bot Tab 的 `×` 或中键仅关闭 Bot Tab 视图并返回当前 Workspace 的 Agent Tab，不调用 `bot.remove.request`。在 Bot Tab 上仍可打开 `?`/`B`/`S`/`n` 等真正弹窗，`modal::render_modal` 照常覆盖。全局列表 `B` 跨本机与在线主机遍历全部 Workspace 逐个（每主机同时 1 个）调用 `bot.get.request`，汇总显示所有非 retired 的 Bot；拿到 Bot 后按主机能力追加 `bot.conversation.list.request` 与 `bot.ticket.list.request`（`includeClosed: true`），以两者的最新时间（对话 `lastActivityAt` 最大值与 ticket `updatedAt` 最大值中较新者）倒序排列，时间缺失或旧 daemon 缺能力/拉取失败时回退到 active 在前、暂停在后，再按 host、Workspace 标题、Workspace ID 的稳定排序（拉取失败静默不阻塞列表，选择跟随原 Bot），`j/k` 选择、`Enter` 切到对应 Workspace 并打开其 Bot Tab、`r` 刷新、`Esc` 关闭；不支持 Bot 的主机会在列表顶部提示。打开后调用 `bot.get.request`：未设置 Bot 时自动进入 Setup 选择 provider / model 并 `bot.setup.request`；已设置时进入 Chat，加载内置对话（`bot.conversation.open.request` 或暂停时的 `bot.conversation.list.request`）与历史（`bot.history.get.request`），并加载 Channel 列表与记忆。运行中的 Bot Chat 每 ~1s 轮询待处理回合（`bot.turn.get.request`）与新增历史（`bot.history.get.request` `afterSequence`），空闲时每 ~3s 轮询；RPC 响应按 workspace/host/conversation 路由回对应 Bot Tab，切走 Tab 后响应不丢失。

Bot Chat 复用普通 Agent Tab 的 Normal/Insert 按键路径：全局与 Tab 键、`i/a` 输入、`Esc` 退出输入（不关闭 Bot Tab）、`Enter` 发送、`Alt+Enter` 换行（无需 tmux 配置）、`Ctrl+J` 运行中暂存排队（底栏 `Message queued [Q]`，点击或 `Q` 看排队详情）、`j/k/PgUp/PgDn/g/G` 滚动（翻页按实际视口高度，滚底恢复 `follow`）、`v` 切换 `全部/对话`（对话模式折叠连续的 silent wake 工作区事件为 `▸ ⋯ N 条工作区事件唤醒`，`Enter`/`Space`/点击可展开/收起）、`[`/`]` 与点击在可见逻辑条目间选择并显示 `▌` 标记、`Ctrl+Y` 复制 Bot 隐藏会话 ID、`Y` 或点击回复标题行时间左侧 `[复制]` 复制 Bot 回复原文、`y/d/p/P` 共享权限审批（合并活跃回合与隐藏会话快照的待审批，路由到真实 `sessionAgentId`）、`c` 子 Agent、`h/l`/`1-9` 切 Tab、`Ctrl+W` 关闭；Bot 专属动作保留 `Space` 暂停（未选中折叠段时）、`x` 取消回合、`R` 重置确认、`s` 设置、`r` 刷新。会话框标题显示 `Bot: <workspace> [provider · status] · <全部|对话>`；Bot 回复标题行右侧同 Agent 在本地 `HH:MM` 左侧显示 `[复制]`（非法/缺失时间安全隐藏、窄屏降级）；隐藏会话通过 `agent.get.request`（`RequestKind::BotSessionSnapshot`，绝不写入公开 `self.agents`）同步 `lastUsage`（Composer 上下文/费用与 `C` 详情）、`promptSuggestion`（空草稿 ghost + `Tab` 接受）和 `pendingPermissions`。进入 Settings / Setup / MemoryEdit / ConfirmReset / ConfirmRemove 子视图后按键由 Bot 子视图独占处理。

| 视图 | 按键 | 动作 |
|---|---|---|
| Chat | `i` / `a` | 进入共享 Composer 的 Insert 模式（草稿按 Tab 隔离） |
| Chat 输入 | `Enter` / `Ctrl+J` | 发送 `bot.message.send.request`（带 `conversationId` + 稳定 `messageId`，失败恢复草稿可用同 id 重试）；运行中有回合时 `Ctrl+J` 暂存排队并显示 `Message queued [Q]`（点击或 Normal `Q` 看 Bot 排队详情；收到 `turn.status == "queued"` 保留该提示） |
| Chat 输入 | `Alt+Enter` | 换行（无需 tmux 配置；`Shift+Enter` 仅在终端/tmux 支持 CSI-u 时可选） |
| Chat 输入 | `Esc` | 退出输入模式 |
| Chat | `j` / `k`、`PgUp` / `PgDn`、`g` / `G` | 滚动对话 / 跳顶 / 跟随底部（焦点在 Sidebar 时 `j/k` 仍操作 Sidebar） |
| Chat | `y` / `d` | 复用快速回复：向 Bot 对话发送 `yes, continue` / `no, deny`（不改动草稿） |
| Chat | `x` | 取消当前运行中的 Bot 回合（`bot.turn.cancel.request`） |
| Chat | `Space` | 选中可折叠过程段时展开 / 收起；否则暂停 / 恢复 Bot（`bot.pause.request` / `bot.resume.request`） |
| Chat | `v` · `[` / `]` · `Enter` | 切换 `全部/对话` 与折叠唤醒事件 / 选择上一条·下一条可见逻辑条目并自动滚动 / 展开·收起选中折叠段（无显式选中且待审批时打开权限详情） |
| Chat | `Ctrl+Y` · `Y` · `f` | 复制 Bot 隐藏会话 `sessionAgentId`（未启动时提示）/ 复制选中 Bot 回复原文（或点击标题行 `[复制]`）/ 提示 Bot 不支持附件并改用 `@` 引用文件（不打开 Share File 弹窗） |
| Chat | `c` | 打开当前 Bot 会话的子 Agent / Bot 分发任务列表（与普通 Agent Tab 相同，`PickerKind::Subagent`；Bot 分发任务默认不自动开 Tab，按需打开） |
| Chat | `R`、`s` / 点击右上角 `[设置]`、`t` / 点击右上角 `[任务]`、`r` | 重置对话确认 / 打开设置（与右上角按钮共用 `open_bot_settings`） / 打开 Bot 任务（Tickets，主机支持 `bot.ticket.*` 时可用） / 刷新 |
| Chat | `h/l`、`1-9` | 在当前 Workspace 的 Tabs（含 Bot Tab）间切换 |
| Chat | `Esc` | 不关闭 Bot Tab（关闭用 `Ctrl+W` 或 `×`） |
| Chat / Bot Tab | `Ctrl+W` | 仅关闭 Bot Tab 视图并回到当前 Workspace 的 Agent Tab |
| Chat 共享 Composer | Model / Thinking / Mode / Subagents / 上下文 | 与 Agent Tab 同底栏：Model 打开 Bot 模型编辑；Thinking 显示 `Thinking: default ▾` 或当前值，点击打开 Thinking Picker 并发送 `bot.update.request`（保留 provider/model/modeId）；Mode 提示 `Bot 权限由 Bot 设置管理，不支持切换 provider Mode`；Subagents 打开 Bot 隐藏会话列表；右侧上下文/费用（`lastUsage` 快照）与 `C` 详情、空草稿 Prompt Suggestion `Tab` 接受同 Agent |
| 设置 | `Esc` / `q` | 返回 Chat |
| 设置 | `PgDn` / `PgUp` | 向下/向上滚动设置内容（10 行，首尾 clamp） |
| Setup / 编辑模型 | `↑` / `↓`、`j` / `k` | Provider 焦点切换 Provider（按 Host + 能力缓存拉取模型）；Model 焦点切换模型 |
| Setup / 编辑模型 | `PgDn` / `PgUp` | 向下/向上翻页移动 Provider / Model / 搜索结果（10 项，首尾 clamp） |
| Setup / 编辑模型 | `Tab` / `Shift+Tab` | 在 Provider → Model → 搜索 → 通知唤醒范围（仅新建且主机支持通知时）间切换字段；唤醒范围焦点内 `↑`/`↓`/`←`/`→`/`Space` 切换并支持点击选项行 |
| Setup / 编辑模型 | `/` 或直接输入 | 聚焦跨 Provider 模型搜索框；多词、大小写不敏感过滤 Provider / Model ID / Label；粘贴自动进入搜索 |
| Setup / 编辑模型 | 搜索焦点：`Backspace` / `Ctrl+U` / `↑`/`↓` / `Enter` | 删除字符 / 清空 / 移动候选 / 应用选中模型并进入 Model 焦点（候选显示 `[provider] model`） |
| Setup / 编辑模型 | `Enter` | Provider 焦点进入 Model；Model 或唤醒范围焦点提交；搜索焦点应用选中模型 |
| Setup / 编辑模型 | `Ctrl+S` / `Ctrl+Enter` / `Alt+Enter` | 提交 `bot.setup.request`（新 Bot，主机支持 `bot.notifications.list.request` 时携带 `wakeScope`）或 `bot.update.request`（编辑模型，保留同 provider 的 mode/thinking） |
| Setup / 编辑模型 | `Esc` | 编辑模型时返回设置；新建时关闭 Bot Tab |
| Setup / 编辑模型 | 鼠标 | 点击搜索框聚焦搜索、点击候选应用模型、点击 Provider/Model/唤醒范围行选择（hover 高亮） |
| 设置 | `e` / `m` | 编辑模型 / 编辑记忆（`bot.memory.get.request` / `bot.memory.update.request`，带 revision 防冲突） |
| 设置 | `w` / `Tab` / 鼠标点击通知唤醒范围行 | 在「仅自己的工作（默认）」(`own`) 与「此 Workspace 中的全部通知」(`all`) 间切换并仅以 `{ workspaceId, wakeScope }` 调用 `bot.update.request` 保存（需主机支持 `bot.notifications.list.request` 且 `bot.wake_scope` 存在；`Tab` 聚焦后可用 `↑`/`↓`/`←`/`→`/`Space`/`Enter` 切换、`Esc`/`Tab` 退出焦点；缺少 `wakeScope` 时隐藏，主机不支持时只读提示；保存失败自动恢复原设置并提示） |
| 设置 | `a` / `[` `]` / `Enter` `E` / `x` `Delete` / `X` | Bot 可启动的 Agent（`agentConfigs`）：添加 / 切换选中 / 编辑 / 移除 / 清空旧授权（按 `bot.permissions.update.request` 提交，写入时自动清空旧 `modes`；亦支持鼠标点击行与 `[+ 添加 Agent]` / `[编辑]` / `[移除]` / `[清空旧授权]`） |
| 设置 | `Space` / 点击 `[✓] 开启 Bot` 开关、`R`、`d` | 开启/关闭 Bot（`bot.pause.request` / `bot.resume.request`，暂停不放历史；`[✓] 开启 Bot` 开关可 hover 高亮 + `[Space]` 徽标并点击，提交中禁用/防重、失败保持原状态并内联报错；主机未声明 `bot.pause.request` + `bot.resume.request` 时只读不可点、`workspace 目录缺失` 时提示恢复目录）/ 重置对话确认 / 移除 Bot 确认 |
| 设置 | `r`、`c`、`s`、`t` | 刷新 / 返回对话 / 重新加载 Channel 与记忆 / 打开任务（Tickets） |
| 任务列表（Tickets） | `↑`/`↓` `j`/`k` `PgUp`/`PgDn` `g`/`G` | 移动选中任务（等待处理优先，其次进行中，最后已关闭） |
| 任务列表（Tickets） | `Enter` / 点击任务行 | 打开选中任务详情（`bot.ticket.get.request`） |
| 任务列表（Tickets） | `c` / 点击 `[显示/隐藏已关闭任务]` | 切换加载并显示已关闭任务（`includeClosed: true`） |
| 任务列表（Tickets） | `r` / `Esc` `q` | 刷新任务列表 / 返回 Chat 或设置 |
| 任务详情（TicketDetail） | `↑`/`↓` `j`/`k` `PgUp`/`PgDn` `g`/`G` | 滚动详情（状态、waiting 问题、Markdown 请求/结果/报告历史、分配 Agent、PR 与检查状态） |
| 任务详情（TicketDetail） | `w` | 回答等待中的阻塞 worker 问题（`bot.ticket.answer.request`，主机需支持 `bot.ticket.answer.request`；`Enter`/`Ctrl+S` 提交、`Esc` 取消、支持粘贴与光标移动） |
| 任务详情（TicketDetail） | `d` / `x` / `f` / `o` | 标记完成（可选结果说明）/ 取消任务（可选说明 + 二次确认）/ 标记失败（可选说明 + 二次确认）/ 重开已关闭任务（`bot.ticket.update.request`） |
| 任务详情（TicketDetail） | 点击同 Workspace 分配的 Agent | 在右侧打开并跳转到对应 Agent Tab |
| 任务详情（TicketDetail） | `r` / `Esc` `q` | 刷新详情 / 返回任务列表 |
| 添加/编辑可启动 Agent | `Tab` / `Shift+Tab` | 在服务提供方 / 模型 / 搜索 / 推理（有选项时）/ 权限模式 / 功能配置间切换字段 |
| 添加/编辑可启动 Agent | `/` 或直接输入 | 聚焦跨 Provider 模型搜索框；多词、大小写不敏感过滤 Provider / Model ID / Label；粘贴自动进入搜索 |
| 添加/编辑可启动 Agent | `↑`/`↓` / `PgUp`/`PgDn` / `Backspace` / `Ctrl+U` / `Enter` | 搜索焦点下移动候选 / 翻页 / 删除字符 / 清空 / 应用选中模型并切到下一字段；亦支持鼠标点击搜索框、候选行、Provider/Model 行 |
| 添加/编辑可启动 Agent | `↑`/`↓` `j`/`k` `←`/`→` `Space` | 切换当前字段选项或开关功能项（联动拉取 `provider.models.list` / `provider.modes.list` / `provider.features.list`；Provider/Model/Mode 列表按 Host + 能力缓存，命中缓存时不再重复拉取） |
| 添加/编辑可启动 Agent | `Enter` / `Ctrl+S` / `Ctrl+Enter` / `Alt+Enter` | 推进到下一字段，末项或 `Ctrl+S` 校验去重并保存 |
| 添加/编辑可启动 Agent | `r` / `Esc` | 重试加载功能配置 / 取消并返回设置 |
| 记忆编辑 | `Ctrl+S` / `Ctrl+Enter` | 保存记忆（`bot.memory.update.request`），支持粘贴，最长 32 KiB |
| 记忆编辑 | `PgDn` / `PgUp` | 向下/向上滚动记忆内容（10 行，首尾 clamp） |
| 记忆编辑 | `Enter` | 换行 |
| 记忆编辑 | `Esc` | 返回设置 |
| 确认弹窗 | `Enter` / `y` | 确认移除（`bot.remove.request`）或重置（优先 `bot.context.reset.request`，否则 `bot.conversation.reset.request`） |
| 确认弹窗 | `Esc` / `n` | 返回设置 |

### 3.11 Modal — Usage（用量额度与历史）

Normal 下按 `u` 打开。打开时分别调用 `provider.usage.list.request`（各 provider 的额度窗口 / 余额 / 明细）和 `provider.usage.ledger.request`（Token 历史，`groupBy: ["provider", "model", "day"]`，默认 7 天）；两者都要求握手 `implemented_capabilities`（或协商 capabilities）里声明对应方法，缺失时不发请求，弹窗内显示不可用提示。`unavailable` 的报告会被隐藏；`error` 报告保留最后一次成功内容并在标题标红。

- 额度区：按报告显示名称 / 套餐 / 账号 / 来源 / 更新时间，窗口显示百分比、进度条与重置时间（`retained` 时不显示相对倒计时），余额显示金额或上限比例，明细逐行展示；窗口行前缀 `❯` 表示当前选中、`★` 表示已 pin（多个窗口可同时 pin）。
- 状态栏角标：底部状态栏右侧复用同份额度数据，显示 Usage 页面中 pin 的窗口（每个窗口为唯一账户缩写 + 单字符盲文进度符号 + 短标签，如 `CO ⠇ wk  CO ⠃ 5h`）；账户缩写由 displayName 生成 2–3 字符大写缩写（多词取首字母如 `DH`，单词取前两字符如 `CO`），冲突时用 accountLabel 缩写/扩展名/数字后缀保证唯一；百分比用 1 个盲文字符表示（`·`=0、`⠁`=1/8、`⠃`=2/8、`⠇`=3/8、`⠏`=4/8、`⠟`=5/8、`⠿`=6/8、`⡿`=7/8、`⣿`=8/8，按当前已用/剩余口径取整）；鼠标点击角标（hover 高亮）打开 Usage 详情；未显式 pin 时按 ait 默认规则（每个 available 报告优先 `summary` 窗口，否则首个可显示窗口），首次 `Space` 会快照默认 pins 再 toggle，全部取消 pin 后隐藏角标；默认「已用」，`t` 切换后同步为「剩余」；连接后自动获取、每 60 秒静默刷新，与弹窗共用请求（并发非强制请求去重、`r` 仍强制刷新），断开/无数据/仅错误报告时隐藏；宽度 ≥90 优先完整，放不下或 72–89 隐藏短标签，仍不够或 <72 隐藏角标（至少给 hints 保留 36 列），左侧按键 hints 独立排版不被覆盖。
- 历史区：按 24h / 7d / 30d 统计 calls、requests、输入/输出/cache token 与 reported cost，并分 By Provider / By Model / By Day 三张表，附占比。切换周期立即发起新查询；若已有请求在途，则等旧响应到达并丢弃后补发新周期的请求，避免把旧周期数据当成新周期。

| 按键 | 动作 |
|---|---|
| `Esc` / `q` | 关闭弹窗 |
| `j` / `k`、`↑` / `↓` | 在额度窗口间移动选中项（选中项自动滚动到可见范围） |
| `Space` | 切换选中额度窗口的 pin 状态（决定右下角状态栏显示哪些用度指标） |
| 鼠标滚轮 | 向上/向下滚动 3 行 |
| `PgDn` / `PgUp` | 翻页（10 行） |
| `g` / `Home`、`G` / `End` | 跳到顶部 / 底部 |
| `r` | 强制刷新额度列表（`forceRefresh: true`）并刷新当前周期历史 |
| `t` | 切换百分比显示：已用（`used`）/ 剩余（`left`） |
| `1` / `2` / `3` | 历史周期切到 24h / 7d / 30d |
| `Tab` / `]`、`Shift+Tab` / `[` | 历史周期向前/向后循环切换 |
| 鼠标点击底栏用度角标 | 打开 Usage 详情弹窗（角标 hover 高亮） |

### 3.12 Modal — Archive Workspace（归档 Workspace）

Normal 下按 `A` 打开（任意焦点）；没有选中的真实 Workspace（或选在合成的 `Other Agents` 上）时仅在状态栏提示 `No workspace selected to archive`，不打开弹窗。弹窗显示 Workspace 标题、警告（与桌面版一致：其 Agent 与终端会停止，Ait 可能删除拥有的 worktree 与未提交变更）以及该 Workspace 内的 Agent 数。

确认后调用 `workspace.archive.request`（`{ workspaceId }`，该能力在 `CAPABILITIES` 中协商）。成功后关闭弹窗，从本地列表移除该 Workspace 及其全部 Agent，并自动选中邻位的 Workspace；失败（含 RPC 错误）保留弹窗、清除 pending 并显示错误。订阅推送的 `workspace.update`（`kind: "remove"`）同样走本地移除与重选逻辑。

| 按键 | 动作 |
|---|---|
| `Enter` / `y` | 确认归档并提交请求 |
| `Esc` | 取消并关闭弹窗 |
| 其他 | 忽略（pending 期间忽略全部按键） |

### 3.13 Modal — Share File（分享本地文件到当前对话）

Normal 下按 `f` 打开。终端 paste 只能传文本、文件本体无法直接粘贴进来，因此弹窗在 ait-tui 所在机器创建一次性投递目录（`$TMPDIR/ait-tui-share/<短id>/`），并生成两条在**本地终端**执行的命令:

- 剪贴板版：先在文件管理器里复制文件（或复制其路径），命令优先用 `wl-paste`（Wayland）读取剪贴板文件 URI，为空时回退 `pbpaste`（macOS），再去掉 `file://` 前缀、解码 `%20` 并用 `basename` 取文件名后 `scp` 到投递目录并以该文件名落盘；打开弹窗时该命令经可靠剪贴板路径复制到剪贴板（本地 CLI → tmux `load-buffer -w` → OSC 52，失败在状态栏提示；弹窗中同时显示全文可手动复制）。
- 通用版：`scp '<本地文件路径>' <user>@<host>:<投递目录>`，把路径换成你要传的文件；`<user>@<host>` 取 ait-tui 所在机器的 `$USER` 与主机名，与你的 SSH 目标不一致时改这一处即可。

弹窗打开期间 UI tick 轮询投递目录；文件大小稳定（跨两次轮询不变）即视为传输完成并在弹窗内显示文件名与大小。`Enter`（或点击窗口内）确认后，文件先移入本机的草稿附件存储（`$TMPDIR/ait-tui-drafts/<短id>/`），投递目录随即删除，附件登记在 Composer 标题上（「附件: 文件名…」），随下一条消息一并发送。大小上限：普通文件 256MiB，图片另受下限约束；普通文件附件要求握手 `implemented_capabilities` 含 `file.upload.request`（门禁在确认时检查，弹窗内报错）。

发送流程：图片（png/jpg/jpeg/gif/webp）读取后 base64 内联到 `agent.message.send.request` 的 `images`；其余文件逐个经 `file.upload.request` + 二进制帧（Begin/Chunk/End，128KiB 分片）上传，全部成功后才发消息并在 `attachments` 中引用返回的 `uploaded_file`。上传期间 Composer 已清空、文本转存为待发送状态；任一上传失败（含断连、RPC 错误）自动把文本与附件恢复回草稿并在状态栏说明原因。文件附件仅支持本机 Agent（上传后的路径在本机 daemon 上），远端 Agent 只发送图片时不受此限。

| 按键 | 动作 |
|---|---|
| `Enter` / 点击窗口内 | 文件已到达时确认附件加入草稿并关闭弹窗；未到达时在弹窗内提示先执行命令 |
| `Esc` / 点击弹窗外 | 关闭弹窗并删除投递目录 |

Insert 模式下另有两处附件快捷键（见 3.3）：`Alt+Backspace` 移除最后一个附件；`Ctrl+U` 清空文本时一并清空全部附件。

### 3.14 左侧栏面板 — Schedules（计划）

Normal 下按 `S` 或点击侧栏顶部 `计划` 菜单在左侧栏打开（替换 Workspace 列表而不覆盖右侧 Timeline/Composer；进入详情或新建/编辑表单时左栏适度加宽并支持折行与滚动，不退回全屏），对应 ait 桌面/移动端的「计划（Schedules）」页面。打开时对本机与所有在线主机分别发 `schedule.list.request`（按主机路由，校验协商能力，缺失则不发请求并在主机分组提示不可用）；多主机时行内 meta 标注主机名，单主机或已过滤到某主机时不显示。列表按派生状态分为「进行中」（active / paused，按 createdAt 降序）与「已结束」（expired / finished / targetGone，按结束时间降序，默认显示 10 条，`+` 再加载 10 条）。每条三行：标题 + 状态徽标（active 绿，paused/expired/finished 灰，targetGone 红）、目标行（Agent 标题 / 新 Agent 配置目录或项目名，带工作区名前缀）、meta 行（cadence · 创建时间 · 上次运行/尚未运行 · 下次运行）。操作进行中在行上显示 `…` 并禁止重复触发，失败在面板底部或表单内显示错误。

| 按键 | 动作 |
|---|---|
| `Esc` / `q` / `S` | 列表视图关闭面板恢复 Workspace 列表；详情视图 `Esc` 返回列表、`q` 关闭面板；删除确认 `Esc`/`n` 取消；表单 `Esc` 取消并返回列表/详情 |
| `j` / `k`、`↑` / `↓` | 列表/详情选择（详情选择运行记录） |
| `PgDn` / `PgUp`、`g` / `G`、`Home` / `End` | 列表翻页/首尾选择；详情滚动/首尾 |
| `Enter` | 列表进入选中计划详情（`schedule.inspect.request`）；详情中在选中 run 上若有 `agentId` 则在右侧跳到该 Agent Tab 并聚焦 Timeline（左栏保留计划详情） |
| `Space` | 暂停 / 恢复选中计划（仅 active / paused，`schedule.pause/resume.request`） |
| `R` | 立即运行选中计划（仅 target=new-agent 且 active / paused，`schedule.run_once.request`） |
| `d` | 在左栏内打开删除二次确认；确认视图 `y` / `Enter` 发 `schedule.delete.request` |
| `n` / `e` | 新建计划（`schedule.create.request`）/ 编辑选中计划（`schedule.update.request`，只提交有变化的字段） |
| `Tab` / `Shift+Tab` | 循环主机过滤（全部 / 各主机） |
| `r` | 刷新列表（详情视图重新 `schedule.inspect.request`） |
| `+` / `=` | 「已结束」再显示 10 条 |
| 表单：`Tab` / `Shift+Tab` | 切换字段（跳过当前类型不适用字段） |
| 表单：`←` / `→`、`↑` / `↓`、`Space`、`Enter` | Host / Workspace / 触发方式 / 目标类型 / Provider / Model / Agent / Run on create 等选择字段切换选项 |
| 表单：文本编辑键 / 粘贴 | 编辑文本字段（统一走 `Composer::apply_edit_key`）；Prompt 多行，`Enter` 换行；其余单行字段 `Enter` 切下一字段 |
| 表单：`PgDn` / `PgUp` | 向下/向上滚动表单内容（10 行，首尾 clamp；切换字段后恢复自动跟随焦点） |
| 表单：`Ctrl+S` / `Ctrl+Enter` / `Alt+Enter` | 校验并提交；校验失败在字段旁折行显示提示 |
| 鼠标 | 点击列表项打开详情、点击运行记录在右侧打开关联 Agent、悬停高亮；左栏滚轮滚动计划/详情/表单，右栏滚轮仍滚动 Timeline |

计划表单字段：Host（新建时）、Workspace、Name、Prompt、触发方式（单次执行 `YYYY-MM-DD HH:MM` / 固定间隔 `30m`、`2h`、`1d` / 日历 Cron 表达式 + IANA 时区，默认 `Asia/Shanghai`）、执行 Agent（每次新建 Agent 的 Provider / Model / cwd，或已有 Agent）、最多运行次数、截止时间、Run on create。编辑时预填，new-agent 配置走 `newAgentConfig`。

### 3.15 左侧栏面板 — History（历史）

按 `Ctrl+H`（Normal 且无弹窗时，可全局切换）或点击侧栏顶部菜单 `历史` 在左侧栏切换打开（替换 Workspace 列表而不覆盖右侧 Timeline/Composer，再次点击、`Ctrl+H`/`W` 或按 `Esc` 返回 Workspace 列表），对应 ait 桌面/移动端的「历史」页面。查询 `agent.history.get.request`（跨本机与在线主机，每主机独立分页，`sort: [{key: "updated_at", direction: "desc"}]`、`page.limit: 200`；主机支持 `agent.subagents.list.request` 时附带 `includeObserved: true`）。列表包含已归档会话，按最近活动倒序并按「今天 / 昨天 / 本周 / 本月 / 更早」分组；每条两行：状态符号 + 标题 + `[已归档]` / `[待处理 N]` 徽标，以及 Workspace · 项目 · 主机 · 分支 · 最近活动。所有目标主机都支持 `agent.history.get.request` 时才提供搜索框（与 ait 的 `agentHistorySearch` 门禁一致），搜索词交给 daemon 做容错匹配，结果仍按时间倒序与日期分组；不满足时点击 `/` 给出提示。`Enter` 或点击行在右侧打开选中会话并聚焦 Timeline（左栏保留历史列表，子 Agent 复用子 Agent Tab 逻辑）；已归档会话需按 `u` 经 `agent.refresh.request` 取消归档后在右侧打开（与 ait 归档会话页的「取消归档」一致）；`a` 归档选中会话，运行中的会话在左栏内弹出确认（与 ait 长按归档确认一致）。主机断开时清理该主机条目；`r` 重新加载全部目标主机。

| 按键 | 动作 |
|---|---|
| `Esc` / `q` | 关闭历史面板恢复 Workspace 列表；搜索焦点下 `Esc` 先返回列表 |
| `j` / `k`、`↑` / `↓`、`PgDn` / `PgUp`、`g` / `G`、`Home` / `End` | 移动选择 / 首尾 |
| `Enter` | 在右侧打开选中会话并聚焦 Timeline；已归档会话提示按 `u` 取消归档 |
| `/` | 聚焦搜索框（仅目标主机都支持历史查询时可用） |
| 搜索焦点：字符 / 粘贴 / 编辑键 | 编辑搜索词（统一走 `Composer::apply_edit_key`，单行）；`Enter` 应用并重新查询 |
| `x` | 清除搜索并重新加载 |
| `Tab` / `Shift+Tab` | 循环主机过滤（全部 / 各主机；单主机时不切换） |
| `r` | 刷新历史列表 |
| `+` / `=` | 按各主机自己的 cursor 加载下一页并合并去重 |
| `a` | 归档选中会话（运行中在左栏内确认：`Enter`/`y` 确认，`Esc`/`n` 取消）；成功后保留在历史列表并标 `[已归档]` |
| `u` | 对已归档选中会话发 `agent.refresh.request` 取消归档并在右侧打开 |
| 鼠标 | 点击搜索框聚焦、点击会话行在右侧打开、悬停高亮；左栏滚轮移动选择，右栏滚轮滚动 Timeline |

### 3.16 Modal — Question（Agent 提问表单）

当待审批权限为 `kind: "question"` 且 `input.questions` 解析成功时，权限条标题显示 `! QUESTION` 与 `[y] Answer / [p] Next pending`（不显示 Allow/Deny 热区，防止误点直接拒绝）；解析失败时自动降级为普通权限条。按 `y` 或点击权限条打开 `Modal::Question`，提交时发 `agent.permission.resolve.request`（`behavior: "allow"` + 保留原 `input` 字段并写入 `updatedInput.answers`）；Dismiss 时若全部题满足 `allowEmpty && options.is_empty()` 则以空答案发 `allow`，否则发 `deny` + `message: "Dismissed by user"`。支持 `ownerAgentId` / `requestingAgentId` 路由、`Esc` / 点击弹窗外保存草稿重开恢复、5 秒无响应进入不确定态（可 `r` 刷新、`Enter` 重试、`Esc` 关闭）以及 RPC 错误/断连自动解锁重试。

| 焦点 / 状态 | 按键 | 动作 |
|---|---|---|
| Options | `↑` / `↓`、`j` / `k` | 在选项与 Other 行间移动光标 |
| Options | `Space` | 切换当前选项（单选/多选）；在 Other 行进入文本输入 |
| Options | `1`–`9` | 快速选择第 N 个选项（单选非末题自动切下一题） |
| Options | `Enter` | Other 行进入输入；单选选中并跳下一题；末题且全部已答则提交 |
| Options | `Tab` / `Shift+Tab` | 多题间循环切换；单题含 Other 时切入文本输入 |
| Options | `d` / `Ctrl+D` | Dismiss / Skip |
| Options | `PgUp` / `PgDn`、滚轮 | 滚动问题内容 |
| Options | `Esc` / 点击弹窗外 | 保存草稿并关闭（不发 RPC） |
| TextInput | 字符 / 粘贴 / 编辑键 | 编辑文本（统一走 `Composer::apply_edit_key`；单行粘贴清换行，multiline 保留换行） |
| TextInput | `PgUp` / `PgDn` | 滚动问题内容（10 行，首尾 clamp） |
| TextInput | `Enter` | multiline 插入换行；单行非末题切下一题、末题已答完提交 |
| TextInput | `Ctrl+Enter` / `Ctrl+S` | 提交表单（multiline 同样用于提交） |
| TextInput | `Tab` / `Shift+Tab` | 多题间切换；单题有选项时切回 Options |
| TextInput | `Ctrl+D` | Dismiss / Skip |
| TextInput | `Esc` | 有选项时退回 Options；纯文本题保存草稿并关闭 |
| 超时不确定态（5s） | `r` / `Enter` / `d` / `Esc` | 刷新状态（`agent.list.request`）/ 重试提交 / Dismiss / 保存关闭 |
| 鼠标 | 点击标签 / 选项 / 输入框 / 按钮 | 切题 / 选选项 / 聚焦输入 / Dismiss / Next 或 Submit |

### 3.17 Modal — Command Center（全局搜索 / 命令面板）

全局 `Ctrl+K`（任意模式 toggle，若无其他弹窗则打开、已打开则关闭）、Normal 下 `/` 或点击侧栏顶部菜单 `搜索` 打开。参考 `ait` Command Center 语义，复用当前已加载的 Workspace、Agent（含子 Agent）与固定动作（新建 Workspace/Agent、打开任务看板/历史/计划/全局 Bot/当前 Bot/用量/在线服务/帮助、切换侧栏显隐与分组、切换 Timeline 视图、刷新、重命名 Tab、归档 Workspace、投递文件、切文件搜索），并接入 `directory.suggestions.request`（`includeFiles: true`, `includeDirectories: false`, `limit: 100`，防抖 1 tick ≈ 120ms，按当前 Workspace/Agent 所属主机路由，旧 daemon 缺失该能力时隐藏文件结果并在文件模式提示升级）。空查询时在顶部展示「最近使用」（本地持久化至 `~/.config/ait-tui/command-center-recent.json`，仅保存项 ID 不存敏感信息，最多 20 条）与最近活跃的 Workspace / Agent（每类默认最多 5 条）。输入时按空白分词匹配，可见字段优先于隐藏关键词。选中 Workspace 切换工作区并聚焦 Timeline；选中 Agent/子 Agent 切换或按子 Agent Tab 策略打开；选中动作直接执行；选中文件时 `Enter`/点击打开（或聚焦已打开的）文件预览 Tab，按 `Ctrl+I` 则向当前 Agent 的 Composer 草稿插入 `@<相对路径> ` 并切到 Insert 模式。

| 按键 | 动作 |
|---|---|
| `Ctrl+K` / `Esc` | 关闭弹窗（回到原模式） |
| `↑` / `↓`、`Ctrl+P` / `Ctrl+N`、`Alt+k` / `Alt+j` | 在结果列表间循环移动选中项 |
| `PgUp` / `PgDn` | 向上/向下翻页移动 10 项（首尾 clamp） |
| `Enter` | 执行当前选中项（切 Workspace/Agent、执行动作、或打开/聚焦文件 Tab） |
| `Ctrl+I` | 选中文件项时，向当前 Agent Composer 插入 `@路径 ` 并进入 Insert 模式 |
| `Tab` / `Shift+Tab` | 在 `[全部]` 与 `[文件]` 搜索范围间切换（切到 `[文件]` 且查询为空时立即拉取当前工作区文件） |
| `Backspace` | `[文件]` 范围且查询为空时返回 `[全部]`；否则删除前一个字符 |
| `Ctrl+U` | 清空搜索框 |
| 字符 / 粘贴 / 光标移动键 | 统一走 `Composer::apply_edit_key`（单行输入） |
| 鼠标 | 点击 `[全部]`/`[文件]` 切换范围、点击结果行执行/打开文件、滚轮移动选中、hover 高亮、点击弹窗外关闭 |

### 3.18 文件预览 Tab（Phase 1：只读预览 + 本地外部编辑器）

> 语法高亮主题（`two-face`）、Markdown 默认预览模式与默认软换行可在设置 → 外观 / 编辑器与查看器配置；切换语法/配色主题清空文件预览渲染缓存。

通过 Command Center 搜索文件并 `Enter`/点击打开，合成为 `file-tab:<workspace_id>:<rel_path>` 接入现有 Tab 栏（支持 `h/l`、`1-9`、`Alt+h/l`、`Ctrl+W`/点击 `×` 关闭；同工作区同名文件自动补父目录消歧；关闭时取消 `fs.file.unsubscribe.request` 订阅）。激活时隐藏 Composer 与权限条；文本/代码由 `two-face`（`syntect-fancy`）+ `syntect-tui` 高亮，Markdown 默认由 `tui-markdown` 渲染，二维视口/滚动条由 `tui-scrollview` 提供；支持 `fs.file.subscribe.request` / `fs.file.update` 自动刷新（后台标记 stale 切回刷新，旧 daemon 降级手动 `r` 刷新）；文件预览框右上角提供 `[复制]` 按钮（hover 高亮、窄屏保留），复制当前文件的完整路径标识。

| 按键 | 动作 |
|---|---|
| `j` / `k`、`↑` / `↓`、滚轮 | 垂直滚动 |
| `PgUp` / `PgDn`、`Ctrl+U` / `Ctrl+D` | 整页 / 半页滚动 |
| `g` / `Home`、`G` / `End` | 跳到文件顶部 / 底部 |
| `←` / `→` | 水平滚动（非折行模式） |
| `w` | 切换软换行 |
| `/` | 开启页内搜索（`Enter` 应用、`Esc` 取消/清除、支持粘贴） |
| `:` | 快速跳转到指定行（`跳转到行:` 输入行号、`Enter` 跳转并高亮目标行、超界自动 clamp 到首/末行、`Esc` 取消/清除高亮） |
| `n` / `N` | 跳到下一个 / 上一个搜索匹配 |
| `v` | Markdown 渲染 / 源码视图切换（`.md`/`.markdown`/`.mdx` 默认渲染） |
| `r` | 手动刷新文件内容 |
| `e` | 仅本地主机文件：暂停 TUI 并按 `$VISUAL`→`$EDITOR`→`nvim`→`vim`→`vi` 启动外部编辑器（退出后自动恢复 TUI 并刷新）；远端主机提示仅支持本地编辑 |
| `Ctrl+Y` / `Y` / 右上角 `[复制]` | 复制当前文件的完整路径标识到剪贴板（按 Tab 标题展示语义：工作区相对路径、`~/` 或绝对路径；标题截断仍复制完整路径，不复制源码/行号/日志/渲染）；右上角 `[复制]` 外观、hover 高亮与点击行为同 Agent ID 复制按钮，窄屏/长路径下保持可见可点；未加载/刷新中、加载失败、二进制/图片仍可复制路径，无路径（空/空白）时不复制并提示状态栏 |
| `Ctrl+W` / 点击 `×` | 关闭文件 Tab 并取消文件订阅 |

### 3.19 Modal — Context Window（当前 Agent 上下文、实时统计与费用）

Normal 下按 `C` 或点击 Composer 底边框右侧的上下文指示（如 `⠇ 42% · $0.18`，hover 下划线）打开。上下文窗口占用来自 `AgentSnapshot.lastUsage`；当主机支持 `agent.statistics.get.request` 时按需拉取实时会话统计（调用/请求数、Fresh/Cache Read/Write 与命中率条、生成速度等，关闭弹窗不轮询），未支持主机自动回退显示 `lastUsage`。底栏指示按阈值着色（`>90%` 红、`≥70%` 黄、其余灰），宽度不足时先隐藏费用保留百分比，过窄（Composer 内宽 `<40` 或剩余空间不足）自动隐藏，不挤占左侧 Model/Thinking/Mode/Subagents 控件与底部状态栏 Usage 角标。

| 按键 | 动作 |
|---|---|
| `Esc` / `C` / `q` / `Enter` | 关闭弹窗 |
| `r` | 手动刷新实时会话统计（主机支持 `agent.statistics.get.request` 时生效） |
| `j` / `k`、`↓` / `↑`、`PgDn` / `PgUp`、`g` / `Home`、`G` / `End` | 滚动统计详情 |
| `u` | 关闭并切换到账号级 Usage 额度弹窗 |
| 鼠标 | 点击弹窗外关闭 |

### 3.20 Modal — Permission Details（权限审批详情、Plan 卡片与多动作选择）

当当前 Agent 有普通权限或 Plan 审批待处理时，权限审批条标题区分 `! PLAN APPROVAL` 与 `! PERMISSION · <kind>`，显示主 allow/deny 动作标签、额外动作计数 `[Enter] Details (+N)` 及队列位置 `(pos/count, total pending)`。Normal 下按 `P`、Timeline 未显式选中条目时按 `Enter` 或点击权限条摘要/`[Enter] Details` 打开 `Modal::PermissionDetail`（Question 类权限仍直达 `Modal::Question`）。弹窗展示 `Agent` / `Kind` / `Tool`、`title` / `description`、完整 `detail`（`shell` 命令+`cwd`、`edit` 路径与着色 diff、`write`/`read`/`search`/`fetch`/`worktree_setup`/`sub_agent`/`unknown` JSON）以及 Plan Markdown（复用 `src/ui/markdown.rs` `MarkdownCache`，支持折叠/展开与状态文本 `Pending approval` / `Proposed plan` / `Submitting…` / `Waiting for host…` / `Response unconfirmed`），底部自动折行列出全部 `actions` 供选择并提交 `selectedActionId`（无 `actions` 时回退 Allow/Deny 不发合成 ID）；5 秒无响应进入 slow/uncertain 态可按 `r`/点击 `[r] Check status` 刷新，RPC 报错或主机断开自动解锁重试。

| 按键 | 动作 |
|---|---|
| `↑` / `↓`、`←` / `→`、`Tab` / `Shift+Tab` | 在全部动作按钮间循环移动高亮选中 |
| `Enter` | 提交当前高亮选中的动作（发送对应 `selectedActionId`） |
| `1`–`9` | 直接选择并提交第 N 个动作（可提交非主动作） |
| `y` / `d` | 触发主 allow / 次主 deny 动作（与权限条一致） |
| `j` / `k`、`PgUp` / `PgDn`、`g` / `Home`、`G` / `End`、滚轮 | 滚动详情正文（Plan Markdown / diff / 命令 / JSON） |
| `Space` | 折叠 / 展开 Plan 卡片 |
| `p` / `]`、`P` / `[` | 在多个待审批权限队列间切到下一条 / 上一条（含跨 Agent；切到 Question 时自动进入 `Modal::Question`） |
| `r` | 检查状态（向对应主机发 `agent.list.request`，uncertain 态同样可点击 `[r] Check status`） |
| `Esc` / `q` / 点击弹窗外 | 关闭弹窗 |
| 鼠标 | 点击 `[‹ Prev]`/`[Next ›]` 切队列、点击 Plan 标题行折叠/展开、点击任意动作按钮提交、点击 `[r] Check status` 检查状态、hover 高亮 |

### 3.21 Modal — Rewind（消息级回退）

对普通 Agent Tab 中选中且带有 `messageId` 的 `user_message` 按 `z` 或点击该消息标题行右侧 `[z 回退]` 打开（主机支持 `agent.rewind.request` 且 Agent 能力至少支持 `conversation` / `files` / `both` 之一时显示，旧 daemon 或无能力隐藏入口）。弹窗采用两步确认（选择回退范围 → 二次确认破坏性影响），提交 `agent.rewind.request`（`agentId` / `messageId` / `mode`）；成功后刷新 timeline/tail，`conversation` / `both` 在原 Agent 草稿为空时把原用户消息放回草稿（按 Tab 隔离，不覆盖非空草稿）。

| 阶段 | 按键 / 鼠标 | 动作 |
|---|---|---|
| 选择模式 | `↑` / `k`、`↓` / `j`、滚轮 | 在可用模式间移动选中 |
| 选择模式 | `PgUp` / `PgDn`、`g` / `Home`、`G` / `End` | 首尾翻页 / 跳转 |
| 选择模式 | `1`–`3` / 点击选项 | 选中对应模式并直接进入二次确认 |
| 选择模式 | `Enter` | 进入二次确认 |
| 选择模式 | `Esc` / 点击 `[取消]` 或弹窗外 | 关闭弹窗 |
| 二次确认 | `Enter` / `y` / 点击 `[确认回退]` | 发送 `agent.rewind.request` 并进入 pending（pending 期间锁定输入，点击弹窗外不关闭） |
| 二次确认 | `Backspace` / `n` / 点击 `[返回]` | 返回模式选择 |
| 二次确认 | `Esc` / 点击 `[取消]` 或弹窗外 | 取消并关闭弹窗（非 pending 时） |

### 3.22 Modal — Git Changes / Diff（只读工作区改动查看器）

> 默认比较模式、忽略空白与软换行可在设置 → 编辑器与查看器配置；弹窗内 `m` / `w` / `W` 仍可临时切换；配色跟随当前主题。

Normal 下按 `D`（或在 Command Center 选择「打开 Git Changes / Diff」）打开当前 Workspace 的只读 Git Changes / Diff 查看器。通过 `checkout.status.get.request` 与 `checkout.diff.get.request` 拉取分支/ahead/behind/dirty/冲突状态与文件 Unified Diff（按主机能力门禁，旧 daemon 缺失能力时清晰提示升级）；宽终端左右分栏、窄终端自动上下分栏；顶部附带当前 Agent 最近回合工具调用触及文件的只读摘要；打开/刷新后同步缓存当前 Workspace 的 `+X -Y` 统计并在 Sidebar 空间充足时轻量展示。不包含 commit/push/rebase/reset 等破坏性写操作。

| 按键 | 动作 |
|---|---|
| `Esc` / `q` / 点击弹窗外 | 关闭弹窗 |
| `Tab` / `Shift+Tab` | 在文件列表与 Unified Diff 视图间切换焦点 |
| `j` / `k`、`↑` / `↓` | 文件焦点：上/下选择文件；Diff 焦点：上/下滚动 1 行 |
| `PgUp` / `PgDn`、`Ctrl+U` / `Ctrl+D` | 翻页（文件列表 10 项；Diff 整页/半页） |
| `g` / `Home`、`G` / `End` | 首/尾文件 或 Diff 顶/底 |
| `Enter` / `l` / `→` | 文件焦点：切入右侧 Diff 视图；Diff 焦点 `l`/`→` 水平右滚 |
| `h` / `←` | Diff 焦点：水平左滚（在最左端时切回文件列表） |
| `[` / `]` | 任意焦点下快速切换上一个 / 下一个文件 |
| `m` / 点击 `[m: Mode]` | 循环切换比较模式（`Uncommitted` / `Base` / `All`）并重新加载 Diff |
| `w` | 切换忽略空白变更（`ignoreWhitespace`）并重新加载 Diff |
| `W` | 切换 Diff 软换行 |
| `r` / 点击 `[r: 刷新]` | 刷新工作区状态与 Diff |
| 鼠标 | 点击文件行选中文件、点击 Diff 区聚焦 Diff、点击模式/刷新按钮、滚轮按所在区域切换文件或滚动 Diff |

### 3.23 左侧任务看板（Task Board，K）

Normal 下按 `K` 或点击侧栏顶部 `任务` 菜单在左侧栏打开/切换（与 History / Schedules / Bot 目录互斥，替换 Workspace 列表而不覆盖右侧 Timeline/Composer；左栏保持 28% 宽度，不进入独立详情页）。参考 `ait` Task Board（`screens/tasks-screen.tsx`、`task-board/model.ts`）：复用现有 Workspaces/Agents 本地模型聚合任务、不新增聚合 RPC；四泳道按 `needs_input → Needs action`、`running/initializing/activeTurn open → Running`、`attention/failed → Review`、其余 `Done` 分组，父子任务聚合（同 Host 父优先、唯一跨 Host 父 ID、循环祖先保护）并按子树最紧急状态汇总泳道与活动时间；列表行显示状态符号/状态/工作区/项目/Host/父任务/`[!N]` 待审批计数/`[等待]`/`[关注]`/`[失败]`/`[Bot]`/`+N` 子任务计数。空态区分加载中/无任务/该主机无任务/该项目无任务/无匹配搜索，错误在左栏底部显示；窄终端自动截断并支持滚动。

选中任务时直接使用原任务动作快捷键操作，不打开单独的任务详情页：`Enter` / `o` / 点击任务行立即在右侧打开对应 Agent Tab（根 Agent 走普通 Tab；子 Agent 与 Bot 分发任务自动加入显式 Tab）并聚焦 Timeline，左栏 Task Board 保持打开可通过 `Tab` 返回继续选择；`x` 停止选中任务（运行中/初始化中/活跃回合，`Action::CancelAgent` -> `agent.cancel.request`）；`Space` 清除选中任务关注（仅 `attention` 且 `requires_attention`，`agent.attention.clear.request`，按主机能力门禁并在握手 `CAPABILITIES` 中声明，本地/远端分别走 `Request`/`RequestTo`，成功后用返回的 `agents` 快照更新本地状态）；`a` 打开左栏内归档确认框（子树含运行中/待审批任务时禁止归档并提示，确认后 `Action::ArchiveAgent` -> `agent.archive.request`）。破坏性归档必须确认，确认框显示时接管其余按键。

| 按键 / 鼠标 | 动作 |
|---|---|
| `K` / 点击 `任务` 菜单 | 打开/切换左侧任务看板（`Esc`/`q` 或再次点击返回 Workspace 列表） |
| `j` / `k`、`↓` / `↑` | 列表选择上/下移动任务行（子任务显示时包含子任务行，首尾 clamp）；选中后可直接使用下方动作键操作该任务 |
| `PgUp` / `PgDn` | 列表翻页移动 10 项 |
| `g` / `Home`、`G` / `End` | 列表跳到首/尾任务 |
| `Enter` / `o` / 点击任务行 | 直接跳转到选中任务对应的 Agent Tab（无单独详情页；子 Agent / Bot 分发任务按显式 Tab 打开）并聚焦 Timeline |
| `/` | 聚焦任务搜索框（支持粘贴；`Enter` 应用、`Esc` 返回列表、`Ctrl+U` 清空输入/已应用搜索） |
| `Tab` / `Shift+Tab` | 循环切换 Host 过滤（全部 / 各主机）并清除 Project 过滤 |
| `p` / `P` | 正向/反向循环 Project 过滤（全部 / 当前 Host 出现的项目） |
| `c` | 显示/隐藏子任务（全局展开/折叠父子任务聚合） |
| `s` | 切换排序（最近活动 / 最早活动） |
| `x` | 停止选中任务（仅运行中/初始化中/活跃回合） |
| `Space` | 清除选中任务 attention（仅 `attention` 且 `requires_attention`，主机需支持 `agent.attention.clear.request`） |
| `a` | 请求归档选中任务（活跃子树禁止；进入确认框） |
| `r` | 刷新 Agent/Workspace 目录与当前 Timeline |
| `Esc` / `q` | 关闭任务看板并恢复 Workspace 列表（`K` 亦可切换关闭） |
| 确认框：`Enter` / `y` | 确认归档并发送 `agent.archive.request` |
| 确认框：`Esc` / `n` | 取消归档并关闭确认框 |
| 鼠标 | 侧栏内滚轮移动列表选中；hover 高亮任务行/搜索行；点击任务行直接打开对应 Agent Tab；点击搜索行聚焦搜索；点击 `任务` 菜单切换面板；点击右侧保留 Timeline/Composer 交互并切焦点 |

### 3.24 Fork（F / `[F 分叉]`，复用新建 Agent 弹窗）

Normal 下选中带 `messageId` 的 Assistant 消息按 `F` 或点击标题行右侧 `[F 分叉]` 打开（主机能力 `agent.fork_context.request` 门禁，旧 daemon 或无能力隐藏入口并提示）。不再使用独立 Fork 确认弹窗：直接打开 `Modal::NewAgent` 的 Fork 模式（标题 `New Agent · Fork`），顶部带入分叉来源/预览与新 Tab 标题；Provider 区替换为当前工作区的 Ait Agent 目录（默认源 Agent，可选 `guru` 等），Model 区按目标 Ait Agent 的 provider/cwd 刷新（`provider.models.list.request`，复用 `BotCatalogCache`/`provider_models_cache`，可搜索与覆盖），交互、校验、`Ctrl+S` 提交立即关闭弹窗与普通新建一致，隐藏 Prompt 区。提交时若目标 Agent/provider 或模型不可用则在弹窗内报错；校验通过后关闭弹窗并按源 Agent 主机发 `agent.fork_context.request`（`agentId` + `boundaryMessageId`），成功后立即发 `agent.create.request`（带入所选目标 Ait Agent 的 `config.provider/cwd/modeId/thinkingOptionId`、覆盖后的 `config.model`、`workspaceId`、幂等键与 `title: Fork · <源标题>`，不启动初始回合）创建新 Agent；创建成功后在当前 Workspace 打开并选中新 Tab，把返回的 `chat_history` 附件挂到新 Agent 的下一条发送消息（`agent.message.send.request` 的 `attachments`，成功后清除），Composer 标题显示 `Fork 上下文: N 条`。上下文/创建 RPC 错误、发送失败与断连清空 in-flight 分叉状态并通过状态栏提示错误；已获取的附件仅在创建成功后挂载。

| 按键 / 鼠标 | 动作 |
|---|---|
| `F`（Normal 选中可分叉 Assistant 消息） / 点击 `[F 分叉]` | 打开新建 Agent 弹窗 Fork 模式（需 `agent.fork_context.request`） |
| `Tab` / `Shift+Tab` | 目标 Ait Agent → Model → Search 循环（跳过 Prompt） |
| 目标 Agent / Model 列表 `↑/↓`、`j/k`、`PgUp/PgDn`、点击 | 选择目标 Ait Agent 或 Model（切换 Agent 刷新其 provider 模型目录） |
| Search 输入 / `Backspace` / 粘贴 / `↑/↓` / `Enter` | 搜索当前目标 Agent provider 的模型并应用 |
| `Ctrl+S` / `Ctrl+Enter` / `Alt+Enter` | 立即关闭弹窗并开始分叉（先取上下文再创建；pending 期间再次按 F 会提示正在分叉） |
| `Esc` / 点击弹窗外 | 取消并关闭弹窗，不创建 Agent |


### 3.25 Modal — 排队消息（Queued Messages，Q / 点击 Message queued [Q]）

在普通 Agent 或 Bot Chat 中，将消息用 `Ctrl+J` 暂存排队后，会话框底边左侧状态提示显示 `Message queued [Q]`（仅该状态可点击；普通状态不注册热区）。点击该提示或 Normal 下按 `Q` 打开 `Modal::QueuedMessages`，捕获当前目标（Agent id 或 Bot workspace id）；弹窗读取实时队列数据（Agent 的 daemon `inputQueue`：`nextTurn` / `nextStep`，以及本客户端乐观提交的排队记录；Bot 的 `status == "queued"` 回合与待确认发送），展示目标 Agent/Bot、ID、Host、消息文本（按宽度折行完整滚动查看）、队列位置/顺序、本地排队时间、图片/附件数量。当目标 Host 声明 `agent.queue.update.request` 时启用交互式管理（编辑、转为 `steer` 引导、移出单条），且执行取消当前回合（`agent.cancel.request`）时自动携带 `keepQueue: true` 保留排队消息（未声明能力的旧 Host 或 Bot 保持只读）。无排队/已发送/出队/队列为空时显示空态；Agent 被归档/移除、Bot 被移除或 Host 断连时自动关闭弹窗并清理本地排队数据；队列快照或实时 `queue_updated` 更新时弹窗内容同步刷新，本地记录与 daemon 队列按 `messageId` 去重归并。

| 按键 / 鼠标 | 动作 |
|---|---|
| `Q`（Normal；Bot 非 Chat 子视图亦可用） / 点击 `Message queued [Q]` | 打开当前 Agent / Bot 排队消息弹窗（不改变 Ctrl+J 排队与发送行为） |
| `Esc` / `Enter` / `q` / `Q` | 关闭弹窗并返回原界面与输入模式（编辑态下 `Esc` 仅取消编辑） |
| `j` / `k`、`↓` / `↑` | 可管理时上下循环选中条目；只读时滚动 1 行 |
| `[` / `]`、`Shift+Tab` / `Tab`、`1`–`9` | 可管理时按相对或编号快速切换选中条目 |
| `e` | 编辑选中的 Host 托管排队消息（进入内嵌编辑器：`Enter`/`Ctrl+S` 保存、`Alt+Enter` 换行、`Esc` 取消） |
| `s` | 将选中的 `nextTurn` 消息转为当前回合下一步引导（`steer`） |
| `d` / `x` / `Delete` | 将选中的排队消息移出队列（单条移除） |
| `PgDn` / `PgUp` | 按可见正文高度（上限 10 行，首尾 clamp）向下 / 向上翻页 |
| `g` / `Home`、`G` / `End` | 跳到顶部 / 底部（可管理时同步选中首/末条） |
| 滚轮 | 向下 / 向上滚动 3 行 |
| 鼠标左键 | 点击弹窗外关闭；hover `Message queued [Q]` 高亮并显示 `[Q]` 徽标 |
| Narrow | 窄终端正文折行、标题/提示截断不溢出，弹窗仍可滚动查看全部内容 |

### 3.26 Modal — 设置（Settings，`,` / `Ctrl+,`）

入口：Normal 下按 `,`；支持 CSI-u 键盘协议的终端全局 `Ctrl+,`（Ins/文本编辑态让位）；Command Center「打开设置（Settings）」；鼠标点击左侧栏底部边框 `[ , 设置 ]`（不增加行数，不挤占顶部菜单按钮）。布局：终端宽 `≥ 76` 列且高 `≥ 18` 行为居中双栏（左栏应用分组导航，右栏设置详情），否则自动降级单栏 `Nav ↔ Detail` 堆栈。打开/关闭不改变 `InputMode`、原焦点与草稿；所有本地修改立即生效并原子写入 `~/.config/ait-tui/settings.json`（损坏 JSON 与非法字段宽容回退默认并提示，未知字段保留，零敏感凭证）。可见分组：通用、外观、编辑器与查看器、通知（P1）、在线服务、快捷键、诊断、关于；P1 在左栏下方挂载「主机」区（默认当前 Workspace 所属主机，否则本机 `Local`）与 HostPicker（`[◈ 主机 (v版本) ▾]`，`H` 或点击循环本机与在线主机，仅一台主机时只读），包含「概览」「智能体」「元数据」「工作区」「提供方」「使用情况」：通过 `daemon.config.get/set.request`（最小字段 patch + 乐观更新 + 失败自动回滚）、`daemon.config.reload.request`、`daemon.get_status.request`、`server.restart.request`（二次确认 + 管理员权限）、`diagnostics.request`（拼合本机环境的诊断报告）按目标主机能力门禁；旧 daemon 缺能力灰显并提示升级 aitd，`backgroundAgentNotifications`/`promptSuggestions`/`gitWorktreeSubcommand` 缺失时隐藏（`hideWhenAbsent`），`mcp.acceptPeers` 缺失按关闭处理；元数据生成（`metadataGeneration.providers` 自动/手动，首选模型复用 `ModelSelectorState` 与按主机 `bot_catalog_cache` 跨 Provider 搜索，需 `provider.available/models.list.request`）、提供方（`provider.snapshot.get/refresh.request` 分组状态列表、`Space` 切换 `providers.<id>.enabled` 最小 patch、`providerConfiguration=false` 只读，`Enter` 打开 `provider.diagnostic.request` 诊断报告并支持 `Ctrl+Y` 复制/`e` 导出/`r` 重试，`provider.snapshot.update` 实时同步不关闭子层）与使用情况（按所选主机路由 `provider.usage.list/ledger.request` 查询额度与 Token 历史，多主机缓存隔离，24h/7d/30d 周期切换与本机 Usage 弹窗直达）；握手后按能力订阅 `server.status.subscribe` 与 `session.events.set_subscription.request` 的 `status.daemon_config_changed` 实时同步缓存基线且不覆盖编辑中草稿。

| 按键 / 鼠标 | 动作 |
|---|---|
| `Esc` | 优先退出子编辑 / 选择子层 / 确认条 → 清空搜索 → 窄屏详情返回分组列表 → 关闭弹窗 |
| `,`（非搜索/编辑态） | 关闭设置弹窗（保留原模式与草稿） |
| `Tab` / `Shift+Tab` | 宽屏在左栏分组 ↔ 右栏详情切换焦点（窄屏单栏忽略） |
| `/` | 聚焦顶部搜索框；实时跨全部分组模糊过滤标题/说明/关键词（搜索态内 `,` 作为输入字符） |
| `j` / `k`、`↑` / `↓`、`PgUp` / `PgDn`、`g` / `G` | 移动分组或设置项（只读行跳过）/ 按视口翻页 / 首尾；切换分组重置详情选中与子视图 |
| `Enter` / `l` / `→` | 左栏进入右栏详情；窄屏进入单栏详情页 |
| `h` / `←`（非枚举切换） | 宽屏返回左栏分组导航 |
| `Enter` / `Space` | 开关切换；动作立即执行（破坏性动作先弹确认条）；枚举 `≤ 3` 项直接循环，`> 3` 项打开内嵌选择子层；文本进入单行行内编辑；多行进入弹窗内多行编辑 |
| 通知（P1）设置项 | 「通知」分组：`启用终端通知`（默认关闭）、`通知方式`（`bell` 终端铃声 / `osc9` OSC 9 弹窗 / `osc777` OSC 777 / `both` 铃声+OSC 9）、`待审批权限`/`Agent 运行出错`/`Agent 回合完成`（后两项默认开启、回合完成默认关闭）、`[发送测试]`（启用后可点，按当前方式发送测试提醒；tmux 下 OSC 需 `set -g allow-passthrough on`）；修改立即生效并持久化；开启后对新待审批权限 / 状态新转入 `error` / 非选中后台回合完成按 3 秒冷却防抖去重发送 |
| `←` / `→`（枚举项） | 枚举 `≤ 3` 项直接切换上一项/下一项 |
| 选择子层：`↑`/`↓`、输入过滤、`Enter`、`Esc` | 实时预览选项（`↑/↓` / `PgUp/PgDn`）、输入过滤、`Enter`/点击确认、`Esc` 还原上次值 |
| 单行文本：`Enter` / `Esc`、粘贴 | 行内编辑（Composer 编辑键与粘贴，换行/控制字符剥离）；`Enter` 保存、`Esc` 放弃还原 |
| 多行文本：`Ctrl+S`、`Enter`、`PgUp/PgDn`、`Esc` | 保存 / 换行 / 滚动 / 取消（多行粘贴，最长 32 KiB） |
| 确认条：`Enter` / `y`、`Esc` / `n`、点击 | 确认破坏性动作（重置所有本地设置、退出在线登录、重启主机守护进程）或取消；等待态锁定防重复提交 |
| `H` / 点击 HostPicker 行 | 切换设置页目标主机（循环本机 + 在线主机），刷新该主机配置与概览状态；仅 1 台主机时只读 |
| 主机概览 | 只读展示主机身份/连接方式/daemon 版本/`server_id` 与 `daemon.get_status`（PID/启动时间/监听/Provider 可用性）；`Enter`/点击 `[重载配置]` 调 `daemon.config.reload` 并展示 applied/restartRequired/override 路径；`Enter`/点击 `[重启守护进程]` 先弹确认条（管理员权限门禁） |
| 主机智能体 / 工作区 | `daemon.config` 开关（MCP 注入、acceptPeers、后台通知、提示建议）与 `←`/`→`/`Enter`/`Space` 切换、追加系统提示词 `Enter` 打开多行编辑（`Ctrl+S` 保存 / `Esc` 取消）、Git 工作树子命令单行编辑（`Enter` 校验保存，正则不合法阻止保存并显示错误）；行保存中显示 `保存中…` 锁定，失败自动回滚并显示 `[r 重试]`；字段缺失按 `hideWhenAbsent` 隐藏 |
| 主机元数据（Metadata） | `模型选择模式` 自动/手动（枚举 ≤3 直接 `←`/`→`/`Space`/`Enter` 循环；切手动若无配置则显示 `首选模型` 并加载 `provider.available/models.list.request` 目录）；`首选模型` 用 `ModelSelectorState` 跨 Provider 搜索（内嵌选择子层过滤/确认），选择后发送最小 patch `{ metadataGeneration: { providers: [{ provider, model }] } }` 热生效，失败自动回滚并 `[r 重试]`；自动发送 `providers: []`；旧 daemon 缺目录能力时仅自动模式；`[刷新目录]` 重新拉取 Provider/模型目录 |
| 主机提供方（Providers） | `provider.snapshot.get.request` 加载，按 `需要处理` / `可用` / `未安装` 分组展示 Provider 状态、模型数、默认模型与错误信息（禁用项归入可用组）；选中 Provider 行：`Space` 切换启用/禁用（最小 patch `{ providers: { <id>: { enabled } } }`，`providerConfiguration=false` 或旧 daemon 缺配置能力时开关只读），`Enter`/点击打开 `Provider 诊断` 报告子层（`provider.diagnostic.request`，`Ctrl+Y` 复制 / `e` 导出 / `r` 重试 / `↑↓ PgUp/PgDn g/G` 滚动 / `Esc` 返回）；`r` 或 `[刷新快照]` 调 `provider.snapshot.refresh.request`（旧 daemon 回退 get）；`provider.snapshot.update` 实时更新缓存不关闭选择子层；缺 `provider.snapshot.get.request` 灰显提示升级 aitd |
| 主机使用情况（Usage） | 按所选主机路由 `provider.usage.list.request` 与 `provider.usage.ledger.request`，展示当前展示口径的额度摘要与 Token 历史摘要（多主机缓存按主机隔离）；`[刷新额度]` 携带 `forceRefresh`、`历史周期` 选题 `24h/7d/30d` 并重查、`[刷新历史]`；本机显示 `[打开用量弹窗 (u) →]` 直达 Usage 弹窗；旧 daemon 缺额度能力灰显提示升级，错误在对应动作行显示 `[r 重试]` |
| 诊断报告子层 | 在「诊断」点击/`Enter` `[运行诊断]` 打开可滚动报告视图（本机环境 + 主机 `diagnostics.request`）：`Ctrl+Y` 复制、`e` 导出到 `/tmp/opencode` 或 `$TMPDIR`、`r` 重试失败、`↑/↓`/`PgUp/PgDn`/`g/G` 滚动、`Esc` 返回；行级按钮亦可复制/导出最近报告 |
| `r` | 刷新当前主机配置 / 概览状态，或重试失败项（行错误重放原目标值、报告重试、本地写盘失败重试）；主机分组中额外：元数据重载配置/重试模型目录、提供方刷新 Provider 快照（`provider.snapshot.refresh`）、使用情况重查额度与历史；本地写盘失败在底部红色条提示（仅本次会话生效） |
| 搜索态：`↑` / `↓`、`Enter`、`Esc` | 在跨分组扁平结果间移动、跳转对应分组并聚焦该项、清空并退出搜索 |
| 鼠标 | 点击搜索框聚焦搜索；点击左栏分组切换（窄屏直接进详情）；点击 HostPicker 循环切换主机；点击右栏设置项选中并触发切换/编辑；点击选择子项/确认条/错误条 `[r 重试]`；滚动滚轮按悬停区域分别滚动左栏/右栏/搜索/子层（3 行/格）；点击弹窗外关闭（子编辑/选择子层/确认条打开时不误关） |

## 4. 新增/修改按键的规范

1. **先定层级**：全局动作放进 `handle_key` 顶部 `Ctrl+<key>` 分支；模式内动作放进对应 `handle_*_key`；不要跨层重复绑定同一组合键。
2. **Ctrl 留给全局与文本编辑**：新全局键统一用 `Ctrl+<小写字母>`，在 Modal 打开时也生效；若像 `Ctrl+W` 这样会破坏/归档上下文的动作，必须加 `state.modal.is_none()` 保护。
3. **字母键不与文本/焦点冲突**：Normal 下的单字母键只能在 Insert 与 Modal 之外生效；必须避开已占用集合 `q i a o u f F S n N A x y d D p P r s m t g k j h l R H L M G v b B K W c C z` 以及 `? / [ ]`、`,` 和数字 `1-9`。大小写成对时表示同类变体（现有 `m`/`t`/`M`：Model/Thinking/Mode；`n`/`N`：新建 Agent/Workspace；`p`/`P`：下一待审批/权限详情），新键优先复用这组语义。
4. **破坏性操作需显式键且不复用 Enter**：取消、归档、拒绝用专门字母（`x`、`d`、`Ctrl+W`），并且未选中对象时走 `status_message` 提示而不是 panic。
5. **列表交互统一**：上下选择 `j/k` 或 `↑/↓`，确认 `Enter`，多焦点切换 `Tab/Shift+Tab`；主界面 `Tab` 固定用于 Sidebar↔Timeline 焦点切换，Modal 内才用于字段切换。
6. **文本输入只走 Composer**：所有输入框统一调用 `Composer::apply_edit_key`，不要另写编辑逻辑；输入态 `Esc` 必须能退回 Normal。
7. **Modal 必须能被 Esc 关闭**，Help 额外接受 `?`/`q`/`Enter`；点击弹窗外也关闭。
8. **状态提示要可读**：条件不满足（未选中 Agent、无可用模型、无模式、无待审批、无工具调用可折叠）时设置 `status_message`，不要静默吞掉或 panic。
9. **一次改齐四处**：按键分派（`src/ui/input.rs`）、帮助面板（`src/ui/modal.rs` 的 `render_help`，归入对应界面区域分组而非模式分组）、本文第 3 节、相关单元测试（`src/ui/mod.rs`、`src/state/mod.rs` 的测试模块）。
10. **Action 走通道**：任何需要 daemon 的按键只返回 `Action`（如 `Action::Request`、`Action::CancelAgent`、`Action::ArchiveAgent`），不直接调用客户端。

## 5. 源码对照

| 关注点 | 文件 |
|---|---|
| 键盘/鼠标分派与优先级 | `src/ui/input.rs` |
| 设置弹窗状态/数据源/渲染/输入 | `src/settings.rs`、`src/state/settings/`、`src/ui/settings/`、`src/ui/input/settings.rs` |
| `Action`、`InputMode`、`Focus`、`Modal` 定义及状态变更 | `src/state/mod.rs` |
| 文本编辑（`Composer::apply_edit_key`） | `src/ui/composer.rs` |
| 帮助面板文案与弹窗渲染 | `src/ui/modal.rs` |
| Tab 栏/时间线/侧边栏渲染 | `src/ui/mod.rs`、`src/ui/sidebar.rs`、`src/ui/timeline.rs` |
| 任务看板模型/状态/左栏渲染 | `src/task_board.rs`、`src/state/task_board.rs`、`src/ui/task_board.rs` |

### 3.27 额度上限自动继续（Quota Resume，对齐 ait ADR-1034）

当当前 Agent Tab（普通 Agent，非文件/Bot 合成 Tab）状态为 `error`、未归档且 `AgentSnapshot.runtimeInfo.extra.quotaFailure` 含有效 `{id, resetsAt?, window?}` 时，在输入框正上方（权限条之后、Composer 之前）显示「因额度上限暂停」卡片。默认恢复时间为服务方 `resetsAt` + 2 分钟（`RESET_GRACE_MS`）；`resetsAt` 缺失、无效或已过期时卡片直接显示本地时间输入框。确认后调用现有 `schedule.create.request`，携带 `quotaFailureId`、固定原 Agent、一次性绝对时间（`cadence: {type:"once", at}`）、`maxRuns: 1`、名称「自动继续」与继续未完成工作的提示词；已有同一中断预约时卡片显示「自动继续已预约」与下次时间，可取消（`schedule.delete.request`）。设备重启/切换后通过 `schedule.list.request` 恢复预约状态；存在未结束预约时每 5 秒刷新列表，预约结算或中断失效后自动消失；届时额度仍未恢复不会自动循环重试。无独立设置开关，失败自动按当前状态出现；共享访客等无权限场景由 daemon 拒绝并在卡片内联报错。

旧 daemon / 能力门禁：ait 的 #1034 没有新增 RPC 方法或能力名；只有新 daemon 才会在 Agent 快照写入 `runtimeInfo.extra.quotaFailure`，旧 daemon 无该字段时卡片不出现。若收到有效失败事实但当前主机握手未声明 `schedule.list.request` + `schedule.create.request` + `schedule.delete.request`，卡片只读显示「当前主机不支持自动继续（请升级 aitd）」，不发请求。失败/断连时清除对应主机缓存与提交锁定；单次操作失败在卡片内联显示错误并可手动重新确认/取消（不自动循环重试创建或取消）；重复确认/取消与列表加载中均被门禁阻止。

| 按键 / 鼠标 | 动作 |
|---|---|
| `e` | 未预约且列表已加载：按默认时间（重置 + 2 分钟）或当前自定义输入确认创建自动继续；提交中/已有预约/列表加载中或加载失败不重复发送 |
| `E` | 切换指定本地时间输入（`YYYY-MM-DD HH:mm`，预填默认时间向上取整到分钟）；再次按或 `Esc` 收起（无重置时间时打开输入框） |
| 输入时间中 | 仅接受数字 `- : 空格 T` 与粘贴过滤；编辑键/Backspace/方向键/Home/End 可用；`Enter` 或 `Ctrl+S` 校验并提交，`Ctrl+U` 清空；`Esc` 返回；其他键被消费，避免误触全局快捷键 |
| `x`（仅已有预约） | 取消自动继续预约（`schedule.delete.request`）；无预约时 `x` 仍为停止/取消当前 Agent |
| `r`（列表加载失败） | 重试 `schedule.list.request`；其他情况下 `r` 仍为刷新列表与 Timeline |
| 点击卡片按钮 | `[e] HH:MM 继续` / `[Enter] 确认` / `[E] 指定时间` / `[Esc] 返回` / `[x] 取消预约` / `[r] 重试加载计划`，hover 高亮；卡片点击不改变输入内容 |
| Timeline 错误条目 | 带 `quotaFailureId` 的 `error` 条目折叠显示「因额度上限暂停」；选中后 `Enter` / `Space` 展开/收起原始错误说明（`v` 切换对话视图时同样保留可展开） |
| 鼠标 / 窄屏 | 卡片 bordered 紧凑排版，按钮与文本按宽度截断不溢出；终端高度不足时卡片自动隐藏以保留 Timeline 与 Composer；失败文字内联折行截断，列表失败优先保留重试按钮 |
