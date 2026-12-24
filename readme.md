# ait-tui

Ait 的终端客户端（Rust TUI）。通过 WebSocket JSON-RPC 连接本机或远端 `aitd`，在终端里管理 Workspace 与 Agent、查看实时对话、审批工具权限、切换模型/思考/模式，以及登录 Ait 在线服务查看在线主机。

[![ait-tui 界面截图（点击查看在线交互演示）](doc/screenshot.png)](https://blog.linjunhalida.com/ait-tui/)

> 点击截图可进入[在线交互演示](https://blog.linjunhalida.com/ait-tui/)；截图与演示均使用虚构数据，不代表任何真实账号或会话内容。可使用 `python3 scripts/record_demo.py` 一键重录演示。

**在线示例**：https://blog.linjunhalida.com/ait-tui/ ｜ **Ait 项目**：https://github.com/ait-app/ait

## 快速开始

前置条件：Rust 工具链（edition 2024，需要 `rustc` 1.85 及以上），以及一个正在运行的 Ait daemon（`aitd`）。

```bash
git clone https://github.com/halida/ait-tui.git
cd ait-tui
cargo run --release
```

启动后会自动寻找本机 daemon 并连接；需要连接远端或覆盖地址时见[连接与配置](#连接与配置)。

## 安装到系统

构建发布版并安装到用户目录（确保 `~/.local/bin` 在 `PATH` 中）：

```bash
cargo build --release
install -Dm755 target/release/ait-tui ~/.local/bin/ait-tui
```

安装到系统目录（需要 sudo）：

```bash
cargo build --release
sudo install -Dm755 target/release/ait-tui /usr/local/bin/ait-tui
```

也可以用 Cargo 直接安装到 Cargo 的 bin 目录：

```bash
cargo install --path .
```

安装后确认：

```bash
ait-tui --version
ait-tui --probe
```

建议使用支持真彩色和盲文字符的终端；复制走可靠剪贴板路径（`wl-copy`/`xclip`/`xsel`/`pbcopy` → tmux `load-buffer -w` → OSC 52，失败状态栏提示可操作原因）。

## 功能

- **焦点框**：可聚焦面板（Sidebar 各面板、Timeline / Bot Chat、Composer、文件预览 Tab、Git Diff 子栏、Bot 子视图）获得焦点时使用 `Thick` 粗框（`┏━┓┃┗━┛`）+ `LightCyan` 加粗边框 + 反色 Cyan 标题，未聚焦统一为 `Plain` 细框 + `DarkGray` + `Gray` 标题；Insert 模式的 Composer 单独使用 `Thick` 绿色粗框 + 反色 Green 标题，同时 Sidebar / Timeline 降为未聚焦，保持单一视觉焦点。
- **终端语义主题**：`src/ui/theme.rs` 定义 Default / Light / Ansi16 / HighContrast 四套语义色板与 `NO_COLOR` 强制无色降级，核心 UI（焦点框、顶部状态、侧栏、Timeline、Markdown、Composer、设置弹窗、文件预览、Git Diff）统一走 Token；设置页可切换配色主题、`two-face` 语法高亮主题（7 个内置主题）与悬停快捷键提示，立即生效并失效 Markdown / Timeline / 文件预览缓存；同时支持 Markdown 默认预览模式与 Git Diff 默认比较模式/忽略空白/软换行，持久化到 `settings.json`。
- **顶部状态行**：显示标题、连接状态/版本、在线主机、计数与待审批；计数统一显示为 `Agents: 总数 / 真实进程数 / 工作中数`（如 `Agents: 24 / 16 / 3`，三色区分：总数 Cyan、真实进程 Green、工作中 Yellow），宽屏后接 `Workspaces:M`；真实进程数统计跨 Host 拥有 provider 进程的 Agent（`initializing`/`idle`/`running`，不含 `closed`/`error` 及内部/observed 会话），工作中数统计正在执行回合的进程（`status == running` 或 `activeTurn` 非空）；鼠标悬停各数字显示注释，断连/初始加载中显示 `-`。
- **Workspace 侧边栏**：顶部一行菜单 `工作区`（默认 Workspace 列表，回到工作区页面）/ `任务`（左栏切换 Task Board 任务看板） / `搜索`（Command Center 弹窗） / `历史`（左栏切换 History） / `计划`（左栏切换 Schedules） / `Bot`（左栏切换全局 Bot 目录），当前激活项反色高亮且右侧对话始终可见；处于 Task Board / History / Schedules / Bot 时 `工作区` 不亮，点击 `工作区` 或 Normal 按 `W` 回到默认列表并高亮 `工作区`；下方按 Status（Needs input / Failed / Ready to review / Working / Done）或 Project 分组，支持折叠、置顶与待审批角标。
- **全局搜索与命令面板（Command Center）**（`Ctrl+K` / Normal `/` / 点击侧栏 `搜索`）：统一搜索 Workspace、Agent（含子 Agent）、常用动作与当前工作区文件（`directory.suggestions.request`，防抖 `limit 100`，按主机能力自动降级）；分组展示与最近使用本地持久化，`↑/↓` 或 `Alt+j/k` 选择、`PgUp/PgDn` 翻页、`Tab` 切 `[全部]`/`[文件]`、`Enter`/点击切换、执行或打开文件预览 Tab，`Ctrl+I` 向 Composer 插入 `@路径`。
- **设置（Settings，本地偏好 + P1 主题/终端通知/主机配置）**（Normal `,` / 支持 CSI-u 终端的 `Ctrl+,` / Command Center「打开设置」/ 点击侧栏底栏 `[ , 设置 ]`）：居中大弹窗（宽屏双栏：左侧应用分组导航 + 右侧设置详情；终端 `< 76` 列或 `< 18` 行自动降级单栏 `Nav ↔ Detail` 堆栈）；顶栏 `/` 跨全部分组模糊搜索标题/说明/关键词，`j/k`、`↑/↓`、`PgUp/PgDn`、`g/G`、`Tab` 切栏、`Esc` 逐层退出，`, ` 关闭且保留原模式与草稿；覆盖「通用」（默认发送行为默认 `steer` / `interrupt` / `queue` 与 `Ctrl+J` 联动、默认对话视图、默认侧栏分组、任务看板默认排序与显示子任务、底栏用量角标开关/百分比口径/管理 Pin 窗口、重置所有本地设置二次确认）、「外观」（配色主题 Default/Light/Ansi16/HighContrast（`NO_COLOR` 非空时强制无色降级且只读）、`two-face` 代码高亮主题（7 个内置主题）、鼠标悬停快捷键提示、始终展开思考过程、工具调用默认详情）、「编辑器与查看器」（外部编辑器命令及生效预览、文件预览默认软换行、Markdown 默认预览模式、Git Diff 默认比较模式/忽略空白/软换行）、「通知」（P1：`启用终端通知` 默认关闭；`通知方式` 可选 BEL 终端铃声 / OSC 9 弹窗 / OSC 777 / 铃声+OSC 9；触发事件 `待审批权限`、`Agent 运行出错`（默认开）与 `Agent 回合完成`（默认关，仅非当前选中后台 Agent）；3 秒全局冷却 + 同类事件去重；`[发送测试]` 启用后可点并按当前方式发送测试提醒；tmux 下 OSC 9/777 通过 DCS passthrough 发送，需终端启用 `set -g allow-passthrough on`，BEL 始终可用；控制字符清洗防注入）、「在线服务」（账号/到期/入口/在线主机摘要、打开管理、退出登录确认）、「快捷键」（与 `?` 帮助同源的只读键位列表）、「诊断」（本地客户端版本/配置路径/数据目录/连接 URL/环境/能力数量，加上主机 `diagnostics.request` 报告：加载/错误重试/`Ctrl+Y`/按钮复制、`e`/按钮导出 `/tmp/opencode` 或 `$TMPDIR`）与「关于」（版本与已连接主机版本差异）；修改立即生效并原子写入 `~/.config/ait-tui/settings.json`（不含任何凭证，损坏/非法字段回退默认并提示），运行时按 `s`/`v`/Usage `t`/`Space` 等变更同步落盘并在重启后恢复。主题/语法主题切换立即失效 Markdown/Timeline/文件预览缓存。P1 在左栏下方挂载「主机」区与 HostPicker（默认当前 Workspace 所属主机，否则 Local；`H` 或点击 `[◈ 主机 (v版本) ▾]` 循环切换本机与在线主机），包含主机概览（`daemon.get_status.request` 状态/PID/启动/监听/Provider 可用性、`daemon.config.reload.request` 重载及 applied/restartRequired/override 路径展示、`server.restart.request` 二次确认 + 管理员权限）、智能体（`daemon.config.get/set.request` 最小 patch 与失败回滚：启用 Ait 工具/MCP 注入、允许其他主机 Agent 调用本机、后台完成通知、后续提示建议、追加系统提示词多行编辑，`hideWhenAbsent` 字段缺失隐藏）、元数据（模型选择模式自动/手动，首选模型复用 `ModelSelectorState` 与按主机 `bot_catalog_cache` 跨 Provider 搜索并最小 patch `metadataGeneration.providers`，`[刷新目录]` 重拉模型目录，旧 daemon 缺目录能力仅自动）、工作区（合并 PR 后自动归档、Git 工作树子命令正则校验）、提供方（`provider.snapshot.get/refresh.request` 按 需要处理/可用/未安装 分组展示状态/模型数/默认模型/错误，`Space` 切换启用/禁用并最小 patch `providers.<id>.enabled`，`providerConfiguration=false` 开关只读，`Enter`/点击打开 `provider.diagnostic.request` Provider 诊断报告子层支持 `Ctrl+Y` 复制/`e` 导出/`r` 重试，`provider.snapshot.update` 实时同步不关闭子层）与使用情况（按所选主机路由 `provider.usage.list/ledger.request` 展示额度与 Token 历史摘要，多主机缓存隔离，支持 24h/7d/30d 周期切换、强制刷新额度/历史及本机 Usage 弹窗直达）；旧 daemon 缺能力灰显并提示升级 aitd，握手按能力订阅 `server.status.subscribe` 与 `session.events.set_subscription.request` 的 `status.daemon_config_changed` 实时同步配置基线且不覆盖编辑中草稿。
- **任务看板 Task Board**（`K` 或点击侧栏顶部 `任务` 菜单在左栏切换，不覆盖右侧对话；也可从 Command Center「打开任务看板（Task Board）」打开）：复用现有 Workspaces/Agents 本地模型按 `Needs action` / `Running` / `Review` / `Done` 四泳道聚合展示（对应 `needs_input` / `running` / `attention|failed` / `done` 语义，无聚合 RPC）；父子任务聚合并在子树间汇总最紧急状态与活动时间，支持 `c` 显示/隐藏子任务；`/` 多词搜索（`Enter` 应用、`Ctrl+U` 清空）、`Tab`/`Shift+Tab` Host 过滤、`p`/`P` Project 过滤、`s` 切换最近/最早排序、`r` 刷新；行内显示状态/工作区/Host/父任务/`[!N]` 待审批/`[等待]`/`[关注]`/`[失败]`/`[Bot]`/`+N` 子任务计数；`j/k` 选中任务后直接使用动作快捷键（无单独详情页）：`Enter`/`o`/点击行直接跳转到对应 Agent Tab（子 Agent / Bot 任务显式开 Tab），`x` 停止运行中 Agent，`Space` 清除 attention（`agent.attention.clear.request`，按主机能力门禁），`a` 归档（活跃子树禁止，左栏内确认框 `Enter/y` 确认、`Esc/n` 取消）；`PgUp/PgDn`、`g/G`、鼠标点击/hover/滚轮与窄终端截断/空态/加载态/错误态均已支持。
- **文件预览 Tab**（Phase 1：只读预览 + 本地外部编辑器）：在 Command Center 点击或按 `Enter` 打开工作区文件为独立 Tab（同工作区同名文件自动补父目录消歧，重复打开复用）；对话（Timeline/Bot Chat）中出现的文件链接（相对/绝对路径、`file://`、Markdown 链接、行内代码路径，支持 `:行号`/`#L行号`）可直接点击打开或聚焦文件 Tab 并跳转到指定行；通过 `fs.explorer.request` 读取并订阅 `fs.file.subscribe.request`/`fs.file.update` 实时刷新（支持本机与远端主机）；采用 `two-face`（`syntect-fancy` 纯 Rust）+ `syntect-tui` 语法高亮（语法主题可在设置 → 外观切换，切换后清空渲染缓存）、`tui-markdown` Markdown 渲染（`v` 切换源码，默认渲染/源码可在设置 → 编辑器与查看器配置）、`tui-scrollview` 视口虚拟化滚动；支持行号、`j/k` 与 `PgUp/PgDn` 整页滚动、`Ctrl+U/Ctrl+D` 半页滚动、`w` 软换行、`/` 页内搜索（`n`/`N` 跳转）、`:` 快速跳转指定行、`r` 刷新、`Ctrl+W` 关闭取消订阅，以及 `e` 暂停 TUI 调用本地外部编辑器（`$VISUAL`→`$EDITOR`→`nvim`→`vim`→`vi`）退出后自动恢复并刷新。
- **Git Changes / Diff 查看器**（`D` 或 Command Center）：只读查看当前 Workspace 的分支、ahead/behind、dirty/冲突状态与文件 Unified Diff（`checkout.status.get.request` / `checkout.diff.get.request`，按主机能力门禁容错）；宽终端左右分栏、窄终端自动上下分栏，支持 `m` 切换比较模式（Uncommitted/Base/All）、`w` 忽略空白、`W` 软换行、`r` 刷新、`[/]` 切文件、`PgUp/PgDn` 与鼠标点击/滚轮（默认比较模式/忽略空白/软换行可在设置 → 编辑器与查看器配置，下次打开生效），配色跟随当前主题，并在顶部显示当前 Agent 最近回合改动文件摘要、在 Sidebar 空间充足时轻量展示缓存的 `+X -Y` 统计。
- **Agent Tab 栏**：顶部多 Tab 切换，状态符号带颜色；支持移动顺序、重命名、归档关闭（`Ctrl+W` 或点击 `×`）。
- **实时对话 Timeline**：用户/助手消息（Markdown 格式化，复用 tui-markdown：标题、粗体/斜体、列表/任务列表、引用/提示块、行内代码、代码块、链接、表格与分隔线；长代码行按宽度截断、宽表格自动换行）、Thinking 摘要、工具调用折叠与展开、中文宽字符折行、流式更新与滚动；运行中的 Agent 在 Timeline 框左下角显示旋转的 `正在工作…` 提示；支持按主机与 Agent 能力对选中的用户消息进行消息级 Rewind（`z` 或点击 `[z 回退]`，两步确认回退对话/文件/两者，回退对话后自动刷新并将原消息放回空草稿）；每条 Assistant 回复标题行右侧时间戳左侧提供 `[复制]` 小按钮（hover 高亮，点击或 Normal 下 `Y` 复制该条回复原始 Markdown 文本，与 ait 语义一致），每条已完成的 Assistant 回合标题行右侧显示本地结束时间与耗时（如 `7s · 10:00`，窄宽度自动降级隐藏）；会话框右上角显示当前 Agent ID `[<agent id>]`，点击或 Normal 下 `Ctrl+Y` 通过可靠剪贴板路径（本地 CLI → tmux `load-buffer -w` → OSC 52，失败有提示）复制完整 ID 到剪贴板（窄终端截断显示但复制完整 ID）；选中带 `messageId` 的 Assistant 消息可按 `F` 或点击 `[F 分叉]` 复用新建 Agent 弹窗的 Fork 模式（选择当前工作区 Ait Agent（如 `guru`）与 Model，`Ctrl+S` 立即关闭弹窗并进入占位 Tab），经 `agent.fork_context.request` 获取 `chat_history` 后再 `agent.create.request` 创建并绑定新 Agent Tab（失败/断连回收占位并提示），下一条消息自动附带分叉上下文（旧 daemon 无能力时隐藏入口）。
- **权限审批与 Plan 卡片**：底部审批条展示待审批摘要、主/次动作标签、额外动作计数与多条 pending 队列位置，`y` 同意/继续（或打开 Question 表单）、`d` 拒绝、`p` 跳到下一个待审批；按 `P`、Timeline 未选中条目时按 `Enter` 或点击权限条打开详情弹窗，查看完整命令+`cwd` / diff / Markdown Plan 卡片（支持 `Space`/点击折叠展开），并用 `↑/↓`+`Enter`、`1`–`9` 或鼠标选择任意非主动作提交，支持多队列切换与慢响应/不确定状态检查。
- **Agent 快速确认**：Agent 返回内容等待确认时，Normal 下直接按 `y` 发送 `yes, continue`、按 `d` 发送 `no, deny`，无需进入输入模式。
- **Composer**：多行输入、粘贴与发送；Insert 模式支持 readline/emacs 风格行编辑（`Ctrl+A/E` 行首尾、`Ctrl+B/F` 左右移一字符、`Ctrl+K` 删至行尾、`Ctrl+D` 删光标处、`Ctrl+H` 退格、`Alt+B/F` 按词移动、`Ctrl+U` 清空；Insert 下 `Ctrl+B`/`Ctrl+K`/`Ctrl+H` 优先行编辑，Normal 仍为侧栏折叠/命令面板/历史，`Ctrl+W` 保持关闭 Tab）；Insert 模式下输入 `/` 弹出当前 Agent/Bot Chat 斜杠命令候选（`agent.commands.list.request`，支持过滤、↑/↓、Enter/Tab/点击应用、Esc 取消与能力降级），输入 `@` 触发当前工作区文件/目录引用补全（`directory.suggestions.request`，防抖、按主机路由、插入 `@相对路径`），空草稿且 Agent 空闲时以暗灰 ghost text 展示后续提示建议（`runtimeInfo.extra.promptSuggestion`，`Tab` 接受）；底边框左侧显示当前 `provider · model`、`Thinking`、`Mode`、`Subagents`，可点击或用快捷键打开选择器切换；右侧显示当前 Agent 的上下文窗口占用与会话费用（如 `⠇ 42% · $0.18`，阈值着色、窄宽自动降级隐藏），点击或按 `C` 打开详情弹窗查看 used/max tokens、剩余窗口、Session Cost 与 Input/Cached/Output 明细（与 `u` 账号级 Usage 额度区分）。
- **排队消息详情**（`Q` / 点击 `Message queued [Q]`）：`Ctrl+J` 排队后会话框底边显示可点击的 `Message queued [Q]`（hover 高亮与 `[Q]` 徽标），点击或 Normal 按 `Q` 打开只读弹窗查看当前 Agent / Bot Chat 的具体排队消息：目标与 ID/Host、每条内容（折行完整显示）、队列位置/顺序（下一轮 / 当前回合下一步 steer / Bot 排队中）、本地时间、图片/附件数量；支持多条列表、实时同步与出队空态、旧 Host 无队列快照降级提示，Agent 归档/移除、Bot 移除、断连自动关闭并清理；`j/k`、`↑/↓`、`PgUp/PgDn`、`g/G`、`Home/End`、滚轮滚动，`Esc`/`Enter`/`q` 或点击弹窗外关闭，不改变既有 `Ctrl+J` 排队与发送行为。
- **新建 Agent**（`n`）：选择 provider / model 并填写初始 Prompt，默认沿用上次选择；支持在 Search 焦点按模型名跨全部 provider 全局搜索并自动切换 provider/model；`Ctrl+S` 提交校验通过后立即关闭弹窗并立刻进入新 Agent 占位 Tab 等待启动完成，后台创建完成后自动绑定真实会话（切换走再切回不影响，不抢焦点，失败自动回收占位并提示）。
- **Workspace Bot**：复刻 ait 的工作区 Bot，与普通 Agent Tab 共用同一套 Tab、会话框（标题/焦点边框/运行中提示/最近用户输入/角色横线）、Composer、子 Agent 与快捷键实现（Bot 只保留对话/设置数据适配层）：首次打开选择 provider / model 创建 Bot，Chat 视图查看并续写对话（统一 Composer 发送 / 草稿隔离 / 运行中 `Ctrl+J` 排队 `Message queued [Q]`（点击或 `Q` 查看详情） / `y`、`d` 快速回复 / 取消回合 / 重置对话 / `f` 提示改用 `@` 引用文件），会话框标题显示 `Bot: <workspace> [provider · status] · <全部|对话>`，回复标题行时间左侧提供 `[复制]` 按钮（`Y` 或点击复制 Bot 回复原文，多条消息以空行连接）并显示本地 `HH:MM`，支持 `v` 切换全部/对话（折叠 silent wake 过程事件）、`[`/`]` 与点击选择条目并显示 `▌`、`Enter`/`Space`/点击展开折叠、按可见视口翻页与滚底恢复跟随、`Ctrl+Y` 复制 Bot 隐藏会话 ID、`P`/`y`/`d`/`p` 共享权限审批（合并活跃回合与隐藏会话快照的待审批并路由到真实 `sessionAgentId`）、Composer 上下文费用与 `C` 详情、Prompt Suggestion `Tab` 接受、点击底栏 `Thinking` 切换 `BotExecution.thinking`（`bot.update.request`，Mode 由 Bot 设置管理）、`@`/`/` 补全；隐藏会话通过 `agent.get.request` 只读快照同步而不混入公开 Agent 列表。会话框右上角提供可点击的 `[任务]` 与 `[设置]` 按钮（分别与 `t`、`s` 共用入口，支持 hover 高亮）：**Bot 任务（Tickets）**支持查看进行中/已关闭任务列表（waiting 优先高亮）、任务详情（waiting 阻塞问题、Markdown 渲染请求/结果/报告历史、分配 Agent 点击跳转、跟踪 PR 与检查状态）、直接回答阻塞 worker 问题（`bot.ticket.answer.request`）及完成/取消/失败/重开（取消与失败二次确认，`bot.ticket.update.request`）；设置视图支持模型修改（Setup / 编辑模型与可启动 Agent 编辑器一样支持跨 Provider 模型搜索，并共用按 Host 与能力缓存的 Provider/Model 目录，命中缓存不重复拉取）、通知唤醒范围切换与保存（支持 `own` 仅自己的工作 / `all` 此 Workspace 全部通知，在 Setup 与设置中均可点击或键盘切换，保存仅发送 `wakeScope` 不覆盖模型、支持能力/字段门禁与失败回退）、记忆编辑、可启动 Agent 配置（Provider/Model/Mode/Thinking 等，支持与新建 Agent 同款跨 Provider 模型搜索，并按 Host 与能力缓存 Provider/Model/Mode 列表，避免重复拉取）、权限摘要与外部 Channel 列表查看，Bot 设置顶部提供可点击的 `[✓] 开启 Bot` 开关（与 `Space` 共用，仿 ait `BotSettingsSection`；关闭调用 `bot.pause.request` 取消执行/排队回合并释放原生会话，开启调用 `bot.resume.request`，提交中锁定防重、失败保留原状态并内联提示、目录缺失时提示先恢复目录、旧 daemon 缺能力只读）及移除，并复用普通 Agent Tab 的 Composer 底栏、Model 控件与子 Agent 控件/列表查看 Bot 会话的子 Agent；运行中自动轮询更新。按 `b` 打开当前 Workspace 的 Bot Tab；按 `B` 或点击侧栏顶部 `Bot` 菜单在左侧栏切换全局 Bot 目录（替换 Workspace 列表而不覆盖右侧对话，再按 `B`/`Esc` 返回），汇总本机与在线主机所有 Workspace 的 Bot，选中或点击后直接在右侧打开对应 Workspace 的 Bot Tab。
- **在线服务登录**（`o`）：浏览器 PKCE 登录或 SSH/远程回调，登录后展示在线主机列表；支持退出登录与自动重连（远程会话中继尚未接入）。
- **历史 History**（`Ctrl+H` 或点击侧栏顶部 `历史` 菜单在左栏切换，不覆盖右侧对话）：与 ait 一致的会话历史，跨主机通过 `agent.history.get.request` 分页展示所有会话（含已归档），按最近活动倒序与今天/昨天/本周/本月/更早分组；支持 daemon 容错搜索（`/` 聚焦、`Enter` 应用、`x` 清除）、`Tab` 主机过滤、`+` 加载更多、`r` 刷新；`Enter`/点击在右侧打开会话，`a` 归档（运行中左栏内二次确认），已归档会话 `u` 取消归档并打开，`Esc`/再次点击返回工作区列表。
- **计划 Schedules**（`S` 或点击侧栏顶部 `计划` 菜单在左栏切换，不覆盖右侧对话）：跨主机在左栏查看计划列表、详情与运行记录（详情/表单自动适度加宽并折行滚动），支持点击打开详情/关联 Agent、暂停/恢复、立即运行、左栏内二次确认删除，以及新建/编辑表单（单次/固定间隔/Cron、新 Agent 或已有 Agent 目标）。
- **用量状态角标**：底部状态栏右侧显示 Usage 页面中 pin 的额度窗口（唯一账户缩写 + 单字符盲文进度符号 + 短标签，如 `CO ⠇ wk`，多个 pin 依次排列；盲文 9 级 `·/⠁/⠃/⠇/⠏/⠟/⠿/⡿/⣿` 以 1 字符表示 0–100%；不同账户自动生成不冲突的 2–3 字符缩写；默认按 ait 规则选 `summary` 或首个窗口，全部取消 pin 后隐藏，默认「已用」，弹窗内按 `t` 后同步为「剩余」）；鼠标点击角标（hover 高亮）打开 Usage 详情；Usage 弹窗内用 `↑/↓` 或 `j/k` 移动选中窗口、`Space` 切换 pin（`❯` 选中、`★` 已 pin）；连接后自动获取并每 60 秒静默刷新，与 Usage 弹窗共用同一份数据与请求；宽度不足时先隐藏周期标签再隐藏角标，无数据/未登录/断连/仅错误报告时隐藏，不遮挡左侧按键 hints。
- **鼠标操作与 `?` 帮助面板**：点击侧边栏/Tab/Timeline/Composer/按钮，滚轮滚动；鼠标悬停可点击项时浮动显示对应快捷键（`[<键>]`，不显示 j/k、h/l 等方向导航键与纯鼠标项）；帮助面板按界面区域分组并附带状态与 Tab 颜色图例，宽屏双栏、窄屏单栏顺序展示全部内容（长行折行不丢键位），底部显示滚动位置，支持 `j/k`、`↑/↓`、`PgUp/PgDn`、`g/G`、`Home/End` 与滚轮滚动，任意点击关闭。所有可上下滚动的视图与弹窗均支持 `PgUp/PgDn` 翻页，同时保留 `j/k`。

## 连接与配置

默认会按以下顺序寻找数据目录并读取 `local-api.token` 与 `config.toml` 的监听地址（默认 `127.0.0.1:7316`，WebSocket 路径 `/v1/ws`）：

1. `--data-dir` / `$AIT_DATA_DIR`
2. `~/.ait`
3. `~/.ait-server-desktop`
4. `~/.ait-server`

本地用户偏好独立保存在 `~/.config/ait-tui/settings.json`（隔离于 daemon 数据目录，写入使用原子 `tmp + rename`，不保存登录凭证）。

### 连接远端 daemon

```bash
ait-tui --url wss://server:7316/v1/ws
```

远端 daemon 必须走 TLS（`wss://` 或 `https://`，裸 `host:port` 对非环回地址自动升级为 `wss://`）；明文 `ws://` / `http://` 仅允许本机环回地址（`127.0.0.1`、`localhost`、`[::1]`）。

也可以先通过 SSH 转发端口，再连接本机地址：

```bash
ssh -L 7316:127.0.0.1:7316 user@server
ait-tui --url ws://127.0.0.1:7316/v1/ws
```

`--url` 同时接受 `host:port`、`http(s)://...` 和完整的 `ws(s)://.../v1/ws` 地址；也可以用 `AIT_SERVER_URL`、`AIT_SERVER_TOKEN` 环境变量覆盖。

### 常用命令行参数

| 参数 | 说明 |
|---|---|
| `--url <URL>` | 覆盖 daemon 地址（`host:port`、`http(s)` 或 `ws(s)` 均可） |
| `--token <TOKEN>` | 覆盖 `AIT_SERVER_TOKEN` 与 `local-api.token` |
| `--data-dir <DIR>` | 指定包含 `local-api.token` / `config.toml` 的数据目录 |
| `--log-file <FILE>` | 将协议与调试日志追加到文件，不污染 TUI 画面 |
| `--probe` | 非交互探测：连接 daemon、握手并打印 workspaces / agents / timeline 摘要后退出 |

## 使用

进入界面后按 `?` 查看按界面区域分组的完整快捷键与颜色图例。常用操作：

| 按键 | 动作 |
|---|---|
| `i` / `a` | 进入 Composer 输入模式 |
| `Enter` / `Shift+Enter` | 发送消息 / 输入换行 |
| `Ctrl+J` | Agent / Bot Chat 运行中时暂存消息到下一轮（排队，不打断当前轮；底部提示 `Message queued [Q]`，点击或 Normal 按 `Q` 查看详情） |
| `Ctrl+Y` | 复制当前 Agent 完整 ID（Bot Tab 复制隐藏会话 `sessionAgentId`，未启动时提示暂无可复制 Agent ID） |
| `Y` / `[复制]` | 复制选中的 Assistant / Bot 回复原始 Markdown 内容（Bot 多条消息以空行连接；与时间戳左侧 `[复制]` 按钮共用） |
| `Ctrl+A/E`、`Ctrl+B/F`、`Ctrl+K`、`Ctrl+D/H` | Composer 行编辑：行首/行尾、左/右移一字符、删至行尾、删光标处/前一个字符（Normal 下 `Ctrl+B`/`Ctrl+K`/`Ctrl+H` 仍为侧栏折叠/命令面板/历史） |
| `Esc` | 退出输入或关闭弹窗 |
| `Tab` / `Shift+Tab` | 在 Sidebar 与 Timeline 之间切换焦点 |
| `j` / `k`、`PgUp` / `PgDn`、`g` / `G` | 移动选择或滚动 Timeline；所有可滚动视图/弹窗均支持 `PgUp` / `PgDn` 翻页 |
| `h` / `l`、`1`–`9` | 切换当前 Workspace 的 Agent Tab |
| `Alt+h` / `Alt+l` | 左/右移动当前 Agent Tab |
| `R` | 重命名当前对象：Sidebar 焦点重命名 Workspace，否则重命名当前 Agent Tab |
| `Ctrl+W` | 归档并关闭当前 Agent Tab |
| `n` | 新建 Agent |
| `N` | 新建 Workspace（Directory / Worktree） |
| `A` | 归档当前 Workspace（确认弹窗） |
| `m` / `t` / `M` | 选择当前 Agent 的 Model / Thinking / Mode（也可点击 Composer 底边框）；Bot Chat 下点击底栏 `Thinking` 切换 `BotExecution.thinking`、`Mode` 提示由 Bot 设置管理、`t`/`T` 保留 Bot Tickets |
| `C` | 查看当前 Agent 上下文窗口占用、会话费用与 Token 明细（也可点击 Composer 底边框右侧上下文指示；弹窗内按 `u` 可切至账号级 Usage 额度） |
| `Q` | 查看当前 Agent / Bot Chat 的排队消息详情（也可点击底部 `Message queued [Q]`；多条列表/空态、只读，`Esc`/`Enter` 关闭） |
| `y` / `d` / `p` / `P` | 有待审批时允许 / 拒绝 / 下一个审批 / 打开权限详情（Plan 卡片与多动作选择）；Agent 等待确认时 `y` / `d` 快速回复 `yes, continue` / `no, deny` |
| `b` / `B` | 打开当前 Workspace 的 Bot Tab / 在左侧栏切换全局 Bot 目录（`B`/`Esc` 返回） |
| `D` | 打开当前 Workspace 的只读 Git Changes / Diff 查看器（`Tab` 切栏、`m` 比较模式、`w` 忽略空白、`W` 换行、`r` 刷新） |
| `W` | 回到默认 Workspace 工作区列表（关闭左栏任务看板/历史/计划/全局 Bot 目录，自动展开并聚焦侧栏） |
| `,` / `Ctrl+,` | 打开/关闭设置弹窗（Normal `,`；支持 CSI-u 的终端兼容全局 `Ctrl+,`；也可点击侧栏底栏 `[ , 设置 ]` 或 Command Center「打开设置」） |
| `K` | 在左侧栏打开/切换任务看板（`Enter`/`o` 打开 Agent、`x` 停止、`Space` 清关注、`a` 归档确认、`/` 搜索、`Tab` 主机、`p` 项目、`c` 子任务、`s` 排序、`Esc/q/W` 返回） |
alida.com/ait-tui/)；截图与演示均使用虚构数据，不代表任何真实账号或会话内容。可使用 `python3 scripts/record_demo.py` 一键重录演示。

**在线示例**：https://blog.linjunhalida.com/ait-tui/ ｜ **Ait 项目**：https://github.com/ait-app/ait

## 快速开始

前置条件：Rust 工具链（edition 2024，需要 `rustc` 1.85 及以上），以及一个正在运行的 Ait daemon（`aitd`）。

```bash
git clone https://github.com/halida/ait-tui.git
cd ait-tui
cargo run --release
```

启动后会自动寻找本机 daemon 并连接；需要连接远端或覆盖地址时见[连接与配置](#连接与配置)。

## 安装到系统

构建发布版并安装到用户目录（确保 `~/.local/bin` 在 `PATH` 中）：

```bash
cargo build --release
install -Dm755 target/release/ait-tui ~/.local/bin/ait-tui
```

安装到系统目录（需要 sudo）：

```bash
cargo build --release
sudo install -Dm755 target/release/ait-tui /usr/local/bin/ait-tui
```

也可以用 Cargo 直接安装到 Cargo 的 bin 目录：

```bash
cargo install --path .
```

安装后确认：

```bash
ait-tui --version
ait-tui --probe
```

建议使用支持真彩色和盲文字符的终端；复制走可靠剪贴板路径（`wl-copy`/`xclip`/`xsel`/`pbcopy` → tmux `load-buffer -w` → OSC 52，失败状态栏提示可操作原因）。

## 功能

- **焦点框**：可聚焦面板（Sidebar 各面板、Timeline / Bot Chat、Composer、文件预览 Tab、Git Diff 子栏、Bot 子视图）获得焦点时使用 `Thick` 粗框（`┏━┓┃┗━┛`）+ `LightCyan` 加粗边框 + 反色 Cyan 标题，未聚焦统一为 `Plain` 细框 + `DarkGray` + `Gray` 标题；Insert 模式的 Composer 单独使用 `Thick` 绿色粗框 + 反色 Green 标题，同时 Sidebar / Timeline 降为未聚焦，保持单一视觉焦点。
- **终端语义主题**：`src/ui/theme.rs` 定义 Default / Light / Ansi16 / HighContrast 四套语义色板与 `NO_COLOR` 强制无色降级，核心 UI（焦点框、顶部状态、侧栏、Timeline、Markdown、Composer、设置弹窗、文件预览、Git Diff）统一走 Token；设置页可切换配色主题、`two-face` 语法高亮主题（7 个内置主题）与悬停快捷键提示，立即生效并失效 Markdown / Timeline / 文件预览缓存；同时支持 Markdown 默认预览模式与 Git Diff 默认比较模式/忽略空白/软换行，持久化到 `settings.json`。
- **顶部状态行**：显示标题、连接状态/版本、在线主机、计数与待审批；计数统一显示为 `Agents: 总数 / 真实进程数 / 工作中数`（如 `Agents: 24 / 16 / 3`，三色区分：总数 Cyan、真实进程 Green、工作中 Yellow），宽屏后接 `Workspaces:M`；真实进程数统计跨 Host 拥有 provider 进程的 Agent（`initializing`/`idle`/`running`，不含 `closed`/`error` 及内部/observed 会话），工作中数统计正在执行回合的进程（`status == running` 或 `activeTurn` 非空）；鼠标悬停各数字显示注释，断连/初始加载中显示 `-`。
- **Workspace 侧边栏**：顶部一行菜单 `工作区`（默认 Workspace 列表，回到工作区页面）/ `任务`（左栏切换 Task Board 任务看板） / `搜索`（Command Center 弹窗） / `历史`（左栏切换 History） / `计划`（左栏切换 Schedules） / `Bot`（左栏切换全局 Bot 目录），当前激活项反色高亮且右侧对话始终可见；处于 Task Board / History / Schedules / Bot 时 `工作区` 不亮，点击 `工作区` 或 Normal 按 `W` 回到默认列表并高亮 `工作区`；下方按 Status（Needs input / Failed / Ready to review / Working / Done）或 Project 分组，支持折叠、置顶与待审批角标。
- **全局搜索与命令面板（Command Center）**（`Ctrl+K` / Normal `/` / 点击侧栏 `搜索`）：统一搜索 Workspace、Agent（含子 Agent）、常用动作与当前工作区文件（`directory.suggestions.request`，防抖 `limit 100`，按主机能力自动降级）；分组展示与最近使用本地持久化，`↑/↓` 或 `Alt+j/k` 选择、`PgUp/PgDn` 翻页、`Tab` 切 `[全部]`/`[文件]`、`Enter`/点击切换、执行或打开文件预览 Tab，`Ctrl+I` 向 Composer 插入 `@路径`。
- **任务看板 Task Board**（`K` 或点击侧栏顶部 `任务` 菜单在左栏切换，不覆盖右侧对话；也可从 Command Center「打开任务看板（Task Board）」打开）：复用现有 Workspaces/Agents 本地模型按 `Needs action` / `Running` / `Review` / `Done` 四泳道聚合展示（对应 `needs_input` / `running` / `attention|failed` / `done` 语义，无聚合 RPC）；父子任务聚合并在子树间汇总最紧急状态与活动时间，支持 `c` 显示/隐藏子任务；`/` 多词搜索（`Enter` 应用、`Ctrl+U` 清空）、`Tab`/`Shift+Tab` Host 过滤、`p`/`P` Project 过滤、`s` 切换最近/最早排序、`r` 刷新；行内显示状态/工作区/Host/父任务/`[!N]` 待审批/`[等待]`/`[关注]`/`[失败]`/`[Bot]`/`+N` 子任务计数；`j/k` 选中任务后直接使用动作快捷键（无单独详情页）：`Enter`/`o`/点击行直接跳转到对应 Agent Tab（子 Agent / Bot 任务显式开 Tab），`x` 停止运行中 Agent，`Space` 清除 attention（`agent.attention.clear.request`，按主机能力门禁），`a` 归档（活跃子树禁止，左栏内确认框 `Enter/y` 确认、`Esc/n` 取消）；`PgUp/PgDn`、`g/G`、鼠标点击/hover/滚轮与窄终端截断/空态/加载态/错误态均已支持。
- **文件预览 Tab**（Phase 1：只读预览 + 本地外部编辑器）：在 Command Center 点击或按 `Enter` 打开工作区文件为独立 Tab（同工作区同名文件自动补父目录消歧，重复打开复用）；对话（Timeline/Bot Chat）中出现的文件链接（相对/绝对路径、`file://`、Markdown 链接、行内代码路径，支持 `:行号`/`#L行号`）可直接点击打开或聚焦文件 Tab 并跳转到指定行；通过 `fs.explorer.request` 读取并订阅 `fs.file.subscribe.request`/`fs.file.update` 实时刷新（支持本机与远端主机）；采用 `two-face`（`syntect-fancy` 纯 Rust）+ `syntect-tui` 语法高亮（语法主题可在设置 → 外观切换，切换后清空渲染缓存）、`tui-markdown` Markdown 渲染（`v` 切换源码，默认渲染/源码可在设置 → 编辑器与查看器配置）、`tui-scrollview` 视口虚拟化滚动；支持行号、`j/k` 与 `PgUp/PgDn` 整页滚动、`Ctrl+U/Ctrl+D` 半页滚动、`w` 软换行、`/` 页内搜索（`n`/`N` 跳转）、`:` 快速跳转指定行、`r` 刷新、`Ctrl+W` 关闭取消订阅，以及 `e` 暂停 TUI 调用本地外部编辑器（`$VISUAL`→`$EDITOR`→`nvim`→`vim`→`vi`）退出后自动恢复并刷新。
- **Git Changes / Diff 查看器**（`D` 或 Command Center）：只读查看当前 Workspace 的分支、ahead/behind、dirty/冲突状态与文件 Unified Diff（`checkout.status.get.request` / `checkout.diff.get.request`，按主机能力门禁容错）；宽终端左右分栏、窄终端自动上下分栏，支持 `m` 切换比较模式（Uncommitted/Base/All）、`w` 忽略空白、`W` 软换行、`r` 刷新、`[/]` 切文件、`PgUp/PgDn` 与鼠标点击/滚轮（默认比较模式/忽略空白/软换行可在设置 → 编辑器与查看器配置，下次打开生效），配色跟随当前主题，并在顶部显示当前 Agent 最近回合改动文件摘要、在 Sidebar 空间充足时轻量展示缓存的 `+X -Y` 统计。
- **Agent Tab 栏**：顶部多 Tab 切换，状态符号带颜色；支持移动顺序、重命名、归档关闭（`Ctrl+W` 或点击 `×`）。
- **实时对话 Timeline**：用户/助手消息（Markdown 格式化，复用 tui-markdown：标题、粗体/斜体、列表/任务列表、引用/提示块、行内代码、代码块、链接、表格与分隔线；长代码行按宽度截断、宽表格自动换行）、Thinking 摘要、工具调用折叠与展开、中文宽字符折行、流式更新与滚动；运行中的 Agent 在 Timeline 框左下角显示旋转的 `正在工作…` 提示；支持按主机与 Agent 能力对选中的用户消息进行消息级 Rewind（`z` 或点击 `[z 回退]`，两步确认回退对话/文件/两者，回退对话后自动刷新并将原消息放回空草稿）。
- **权限审批与 Plan 卡片**：底部审批条展示待审批摘要、主/次动作标签、额外动作计数与多条 pending 队列位置，`y` 同意/继续（或打开 Question 表单）、`d` 拒绝、`p` 跳到下一个待审批；按 `P`、Timeline 未选中条目时按 `Enter` 或点击权限条打开详情弹窗，查看完整命令+`cwd` / diff / Markdown Plan 卡片（支持 `Space`/点击折叠展开），并用 `↑/↓`+`Enter`、`1`–`9` 或鼠标选择任意非主动作提交，支持多队列切换与慢响应/不确定状态检查。
- **Agent 快速确认**：Agent 返回内容等待确认时，Normal 下直接按 `y` 发送 `yes, continue`、按 `d` 发送 `no, deny`，无需进入输入模式。
- **Composer**：多行输入、粘贴与发送；Insert 模式支持 readline/emacs 风格行编辑（`Ctrl+A/E` 行首尾、`Ctrl+B/F` 左右移一字符、`Ctrl+K` 删至行尾、`Ctrl+D` 删光标处、`Ctrl+H` 退格、`Alt+B/F` 按词移动、`Ctrl+U` 清空；Insert 下 `Ctrl+B`/`Ctrl+K`/`Ctrl+H` 优先行编辑，Normal 仍为侧栏折叠/命令面板/历史，`Ctrl+W` 保持关闭 Tab）；Insert 模式下输入 `/` 弹出当前 Agent/Bot Chat 斜杠命令候选（`agent.commands.list.request`，支持过滤、↑/↓、Enter/Tab/点击应用、Esc 取消与能力降级），输入 `@` 触发当前工作区文件/目录引用补全（`directory.suggestions.request`，防抖、按主机路由、插入 `@相对路径`），空草稿且 Agent 空闲时以暗灰 ghost text 展示后续提示建议（`runtimeInfo.extra.promptSuggestion`，`Tab` 接受）；底边框左侧显示当前 `provider · model`、`Thinking`、`Mode`、`Subagents`，可点击或用快捷键打开选择器切换；右侧显示当前 Agent 的上下文窗口占用与会话费用（如 `⠇ 42% · $0.18`，阈值着色、窄宽自动降级隐藏），点击或按 `C` 打开详情弹窗查看 used/max tokens、剩余窗口、Session Cost 与 Input/Cached/Output 明细（与 `u` 账号级 Usage 额度区分）。
- **新建 Agent**（`n`）：选择 provider / model 并填写初始 Prompt，默认沿用上次选择；支持在 Search 焦点按模型名跨全部 provider 全局搜索并自动切换 provider/model；`Ctrl+S` 提交校验通过后立即关闭弹窗并立刻进入新 Agent 占位 Tab 等待启动完成，后台创建完成后自动绑定真实会话（切换走再切回不影响，不抢焦点，失败自动回收占位并提示）。
- **Workspace Bot**：复刻 ait 的工作区 Bot，与普通 Agent Tab 共用同一套 Tab、会话框（标题/焦点边框/运行中提示/最近用户输入/角色横线）、Composer、子 Agent 与快捷键实现（Bot 只保留对话/设置数据适配层）：首次打开选择 provider / model 创建 Bot，Chat 视图查看并续写对话（统一 Composer 发送 / 草稿隔离 / 运行中 `Ctrl+J` 排队 `Message queued [Q]`（点击或 `Q` 查看详情） / `y`、`d` 快速回复 / 取消回合 / 重置对话 / `f` 提示改用 `@` 引用文件），会话框标题显示 `Bot: <workspace> [provider · status] · <全部|对话>`，回复标题行时间左侧提供 `[复制]` 按钮（`Y` 或点击复制 Bot 回复原文，多条消息以空行连接）并显示本地 `HH:MM`，支持 `v` 切换全部/对话（折叠 silent wake 过程事件）、`[`/`]` 与点击选择条目并显示 `▌`、`Enter`/`Space`/点击展开折叠、按可见视口翻页与滚底恢复跟随、`Ctrl+Y` 复制 Bot 隐藏会话 ID、`P`/`y`/`d`/`p` 共享权限审批（合并活跃回合与隐藏会话快照的待审批并路由到真实 `sessionAgentId`）、Composer 上下文费用与 `C` 详情、Prompt Suggestion `Tab` 接受、点击底栏 `Thinking` 切换 `BotExecution.thinking`（`bot.update.request`，Mode 由 Bot 设置管理）、`@`/`/` 补全；隐藏会话通过 `agent.get.request` 只读快照同步而不混入公开 Agent 列表。会话框右上角提供可点击的 `[任务]` 与 `[设置]` 按钮（分别与 `t`、`s` 共用入口，支持 hover 高亮）：**Bot 任务（Tickets）**支持查看进行中/已关闭任务列表（waiting 优先高亮）、任务详情（waiting 阻塞问题、Markdown 渲染请求/结果/报告历史、分配 Agent 点击跳转、跟踪 PR 与检查状态）、直接回答阻塞 worker 问题（`bot.ticket.answer.request`）及完成/取消/失败/重开（取消与失败二次确认，`bot.ticket.update.request`）；设置视图支持模型修改（Setup / 编辑模型与可启动 Agent 编辑器一样支持跨 Provider 模型搜索，并共用按 Host 与能力缓存的 Provider/Model 目录，命中缓存不重复拉取）、通知唤醒范围切换与保存（支持 `own` 仅自己的工作 / `all` 此 Workspace 全部通知，在 Setup 与设置中均可点击或键盘切换，保存仅发送 `wakeScope` 不覆盖模型、支持能力/字段门禁与失败回退）、记忆编辑、可启动 Agent 配置（Provider/Model/Mode/Thinking 等，支持与新建 Agent 同款跨 Provider 模型搜索，并按 Host 与能力缓存 Provider/Model/Mode 列表，避免重复拉取）、权限摘要与外部 Channel 列表查看，Bot 设置顶部提供可点击的 `[✓] 开启 Bot` 开关（与 `Space` 共用，仿 ait `BotSettingsSection`；关闭调用 `bot.pause.request` 取消执行/排队回合并释放原生会话，开启调用 `bot.resume.request`，提交中锁定防重、失败保留原状态并内联提示、目录缺失时提示先恢复目录、旧 daemon 缺能力只读）及移除，并复用普通 Agent Tab 的 Composer 底栏、Model 控件与子 Agent 控件/列表查看 Bot 会话的子 Agent；运行中自动轮询更新。按 `b` 打开当前 Workspace 的 Bot Tab；按 `B` 或点击侧栏顶部 `Bot` 菜单在左侧栏切换全局 Bot 目录（替换 Workspace 列表而不覆盖右侧对话，再按 `B`/`Esc` 返回），汇总本机与在线主机所有 Workspace 的 Bot，选中或点击后直接在右侧打开对应 Workspace 的 Bot Tab。
- **在线服务登录**（`o`）：浏览器 PKCE 登录或 SSH/远程回调，登录后展示在线主机列表；支持退出登录与自动重连（远程会话中继尚未接入）。
- **历史 History**（`Ctrl+H` 或点击侧栏顶部 `历史` 菜单在左栏切换，不覆盖右侧对话）：与 ait 一致的会话历史，跨主机通过 `agent.history.get.request` 分页展示所有会话（含已归档），按最近活动倒序与今天/昨天/本周/本月/更早分组；支持 daemon 容错搜索（`/` 聚焦、`Enter` 应用、`x` 清除）、`Tab` 主机过滤、`+` 加载更多、`r` 刷新；`Enter`/点击在右侧打开会话，`a` 归档（运行中左栏内二次确认），已归档会话 `u` 取消归档并打开，`Esc`/再次点击返回工作区列表。
- **计划 Schedules**（`S` 或点击侧栏顶部 `计划` 菜单在左栏切换，不覆盖右侧对话）：跨主机在左栏查看计划列表、详情与运行记录（详情/表单自动适度加宽并折行滚动），支持点击打开详情/关联 Agent、暂停/恢复、立即运行、左栏内二次确认删除，以及新建/编辑表单（单次/固定间隔/Cron、新 Agent 或已有 Agent 目标）。
- **用量状态角标**：底部状态栏右侧显示 Usage 页面中 pin 的额度窗口（唯一账户缩写 + 单字符盲文进度符号 + 短标签，如 `CO ⠇ wk`，多个 pin 依次排列；盲文 9 级 `·/⠁/⠃/⠇/⠏/⠟/⠿/⡿/⣿` 以 1 字符表示 0–100%；不同账户自动生成不冲突的 2–3 字符缩写；默认按 ait 规则选 `summary` 或首个窗口，全部取消 pin 后隐藏，默认「已用」，弹窗内按 `t` 后同步为「剩余」）；鼠标点击角标（hover 高亮）打开 Usage 详情；Usage 弹窗内用 `↑/↓` 或 `j/k` 移动选中窗口、`Space` 切换 pin（`❯` 选中、`★` 已 pin）；连接后自动获取并每 60 秒静默刷新，与 Usage 弹窗共用同一份数据与请求；宽度不足时先隐藏周期标签再隐藏角标，无数据/未登录/断连/仅错误报告时隐藏，不遮挡左侧按键 hints。
- **鼠标操作与 `?` 帮助面板**：点击侧边栏/Tab/Timeline/Composer/按钮，滚轮滚动；鼠标悬停可点击项时浮动显示对应快捷键（`[<键>]`，不显示 j/k、h/l 等方向导航键与纯鼠标项）；帮助面板按界面区域分组并附带状态与 Tab 颜色图例，宽屏双栏、窄屏单栏顺序展示全部内容（长行折行不丢键位），底部显示滚动位置，支持 `j/k`、`↑/↓`、`PgUp/PgDn`、`g/G`、`Home/End` 与滚轮滚动，任意点击关闭。所有可上下滚动的视图与弹窗均支持 `PgUp/PgDn` 翻页，同时保留 `j/k`。

## 连接与配置

默认会按以下顺序寻找数据目录并读取 `local-api.token` 与 `config.toml` 的监听地址（默认 `127.0.0.1:7316`，WebSocket 路径 `/v1/ws`）：

1. `--data-dir` / `$AIT_DATA_DIR`
2. `~/.ait`
3. `~/.ait-server-desktop`
4. `~/.ait-server`

本地用户偏好独立保存在 `~/.config/ait-tui/settings.json`（隔离于 daemon 数据目录，写入使用原子 `tmp + rename`，不保存登录凭证）。

### 连接远端 daemon

```bash
ait-tui --url wss://server:7316/v1/ws
```

远端 daemon 必须走 TLS（`wss://` 或 `https://`，裸 `host:port` 对非环回地址自动升级为 `wss://`）；明文 `ws://` / `http://` 仅允许本机环回地址（`127.0.0.1`、`localhost`、`[::1]`）。

也可以先通过 SSH 转发端口，再连接本机地址：

```bash
ssh -L 7316:127.0.0.1:7316 user@server
ait-tui --url ws://127.0.0.1:7316/v1/ws
```

`--url` 同时接受 `host:port`、`http(s)://...` 和完整的 `ws(s)://.../v1/ws` 地址；也可以用 `AIT_SERVER_URL`、`AIT_SERVER_TOKEN` 环境变量覆盖。

### 常用命令行参数

| 参数 | 说明 |
|---|---|
| `--url <URL>` | 覆盖 daemon 地址（`host:port`、`http(s)` 或 `ws(s)` 均可） |
| `--token <TOKEN>` | 覆盖 `AIT_SERVER_TOKEN` 与 `local-api.token` |
| `--data-dir <DIR>` | 指定包含 `local-api.token` / `config.toml` 的数据目录 |
| `--log-file <FILE>` | 将协议与调试日志追加到文件，不污染 TUI 画面 |
| `--probe` | 非交互探测：连接 daemon、握手并打印 workspaces / agents / timeline 摘要后退出 |

## 使用

进入界面后按 `?` 查看按界面区域分组的完整快捷键与颜色图例。常用操作：

| 按键 | 动作 |
|---|---|
| `i` / `a` | 进入 Composer 输入模式 |
| `Enter` / `Shift+Enter` | 发送消息 / 输入换行 |
| `Ctrl+J` | Agent / Bot Chat 运行中时暂存消息到下一轮（排队，不打断当前轮；底部提示 `Message queued [Q]`，点击或 Normal 按 `Q` 查看详情） |
| `Ctrl+Y` | 复制当前 Agent 完整 ID（Bot Tab 复制隐藏会话 `sessionAgentId`，未启动时提示暂无可复制 Agent ID） |
| `Y` / `[复制]` | 复制选中的 Assistant / Bot 回复原始 Markdown 内容（Bot 多条消息以空行连接；与时间戳左侧 `[复制]` 按钮共用） |
| `Ctrl+A/E`、`Ctrl+B/F`、`Ctrl+K`、`Ctrl+D/H` | Composer 行编辑：行首/行尾、左/右移一字符、删至行尾、删光标处/前一个字符（Normal 下 `Ctrl+B`/`Ctrl+K`/`Ctrl+H` 仍为侧栏折叠/命令面板/历史） |
| `Esc` | 退出输入或关闭弹窗 |
| `Tab` / `Shift+Tab` | 在 Sidebar 与 Timeline 之间切换焦点 |
| `j` / `k`、`PgUp` / `PgDn`、`g` / `G` | 移动选择或滚动 Timeline；所有可滚动视图/弹窗均支持 `PgUp` / `PgDn` 翻页 |
| `h` / `l`、`1`–`9` | 切换当前 Workspace 的 Agent Tab |
| `Alt+h` / `Alt+l` | 左/右移动当前 Agent Tab |
| `R` | 重命名当前对象：Sidebar 焦点重命名 Workspace，否则重命名当前 Agent Tab |
| `Ctrl+W` | 归档并关闭当前 Agent Tab |
| `n` | 新建 Agent |
| `N` | 新建 Workspace（Directory / Worktree） |
| `A` | 归档当前 Workspace（确认弹窗） |
| `m` / `t` / `M` | 选择当前 Agent 的 Model / Thinking / Mode（也可点击 Composer 底边框）；Bot Chat 下点击底栏 `Thinking` 切换 `BotExecution.thinking`、`Mode` 提示由 Bot 设置管理、`t`/`T` 保留 Bot Tickets |
| `C` | 查看当前 Agent 上下文窗口占用、会话费用与 Token 明细（也可点击 Composer 底边框右侧上下文指示；弹窗内按 `u` 可切至账号级 Usage 额度） |
| `y` / `d` / `p` | 有待审批时允许 / 拒绝 / 下一个审批；Agent 等待确认时 `y` / `d` 快速回复 `yes, continue` / `no, deny`（Bot Tab 同样适用） |
| `b` / `B` | 打开当前 Workspace 的 Bot Tab / 在左侧栏切换全局 Bot 目录（`B`/`Esc` 返回） |
| `D` | 打开当前 Workspace 的只读 Git Changes / Diff 查看器（`Tab` 切栏、`m` 比较模式、`w` 忽略空白、`W` 换行、`r` 刷新） |
| `W` | 回到默认 Workspace 工作区列表（关闭左栏任务看板/历史/计划/全局 Bot 目录，自动展开并聚焦侧栏） |
| `,` / `Ctrl+,` | 打开/关闭设置弹窗（Normal `,`；支持 CSI-u 的终端兼容全局 `Ctrl+,`；也可点击侧栏底栏 `[ , 设置 ]` 或 Command Center「打开设置」） |
| `K` | 在左侧栏打开/切换任务看板（`Enter`/`o` 打开 Agent、`x` 停止、`Space` 清关注、`a` 归档确认、`/` 搜索、`Tab` 主机、`p` 项目、`c` 子任务、`s` 排序、`Esc/q/W` 返回） |
| `o` | 打开在线服务登录与在线主机列表 |
| `u` | 查看用量额度与 Token 历史（`r` 刷新、`t` 切换已用/剩余、`1/2/3` 切换周期） |
| `S` | 在左侧栏打开/切换计划列表（`r` 刷新、`Tab` 主机过滤、`n` 新建、`e` 编辑、`Space` 暂停/恢复、`R` 立即运行、`d` 删除、`Esc` 返回） |
| `f` | 分享本地文件到当前对话（弹窗给出本地终端命令，文件到达后确认附加，发送时一并上传；图片内联、其余文件经 `file.upload.request` 上传） |
| `x` | 取消当前运行中的 Agent |
| `z` | 回退到当前选中的用户消息（Rewind：按能力选择回退对话/文件/两者并二次确认） |
| `F` | 分叉选中的 Assistant 消息到新 Agent Tab（复用新建 Agent 弹窗的 Fork 模式，可选工作区 Ait Agent/Model；新 Tab 首条消息附带对话上下文） |
| `r` | 刷新列表与当前 Timeline |
| `Ctrl+K` / `/` | 打开全局搜索与命令面板（Command Center；Normal/Modal 下 `Ctrl+K` 切换，Insert Composer 中为删至行尾） |
| `Ctrl+H` | 在左侧栏打开/关闭历史面板（History；Insert Composer 中为 Backspace） |
| `Ctrl+B` | 折叠/展开侧边栏（Insert Composer 中为光标左移） |
| `q` / `Ctrl+Q` | 退出 |

完整按键规范与交互约定见 [doc/keybindings.md](doc/keybindings.md)。

## 开发与测试

```bash
cargo test
cargo clippy --all-targets
cargo run -- --probe
```

## 文档

文档索引见 [doc/README.md](doc/README.md)，包括需求记录、按键系统设计与历史决策；MVP 设计见 [DESIGN.md](DESIGN.md)。
