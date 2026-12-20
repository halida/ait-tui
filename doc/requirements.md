# ait-tui 需求记录

> 结论：用户关于 `ait-tui` 的每条需求都按时间记录在本文，新增需求时在表末追加并写清状态与落点，不能只留在聊天里。初始 MVP 细节见 [DESIGN.md](../DESIGN.md)，按键规范见 [keybindings.md](keybindings.md)。

## 需求清单

| 日期 | 类型 | 需求与决定（含用户原话/意图） | 状态与落点 |
|---|---|---|---|
| 2026-12-18 | 方案 | 「可以做一个 ait 的 tui 版本吗？思考一下方案。」→ 对比 TS/OpenTUI 与 Rust TUI，随后决定「用 rust tui 做一个类似的，先跑通主要功能」 | 已完成，方案见 `DESIGN.md`：Rust + `ratatui` + `crossterm` + `tokio` |
| 2026-12-18 | MVP | 严格按 `DESIGN.md` 实现 Ait Rust TUI MVP，独立 Cargo 项目，不修改 `ait-app` / `ait-center` | 已完成，`426ed4f`；包含零配置连 daemon、CLI 参数、侧边栏、Timeline、权限审批 `y/d/p`、Composer、新建 Agent、`?` 帮助、`--probe`、自动重连、测试/clippy |
| 2026-12-19 | 交互 | 「先 commit，然后支持一下鼠标点击。」 | 已完成，`0386a3e`；点击侧边栏/Tab/Timeline 工具调用/Composer/权限按钮/弹窗，支持滚轮 |
| 2026-12-19 | 交互 | 「左边区域可以按照 ait 一样改分组。」 | 已完成，`0386a3e`；支持 Status（Pinned / Needs input / Failed / Ready to review / Working / Done）与 Project 分组和折叠 |
| 2026-12-19 | 布局 | 「左边分组有问题，应该是工作区。右边上面有 tab，和 ait 的格局一样。」 | 已完成，`0386a3e`；左侧按 Workspace 分组，右侧顶部显示 Agent Tab 栏 |
| 2026-12-19 | 交互 | 「怎么关掉当前 tab」→ 确认快捷键 `Ctrl + w` | 已完成，`0386a3e`；`Ctrl+W` 或点击 Tab 的 `×` 归档当前 Agent，并自动切到相邻 Tab |
| 2026-12-19 | 展示 | 「怎么看当前的 agent 用的是什么？」「按照原先 ait 的位置和内容展示出来」→ 展示 `provider · model`、`Thinking`、`Mode` | 已完成，`9a1b119`；信息显示在 Composer 底边框，有值才显示 |
| 2026-12-19 | 布局 | 「尽量节省位置，把这几个放在框的底部，和框重合」 | 已完成，`9a1b119`；用 `Block::title_bottom` 嵌在 Composer 底边框上，不增加输入框高度 |
| 2026-12-19 | 交互 | 「然后和原先 ait 版本一样，可以点击选择和切换。」→ 点击 Model / Thinking / Mode 弹选择面板并切换 | 已完成，`32b29b7`；支持过滤、滚轮、Enter 确认与点击弹窗外关闭 |
| 2026-12-19 | 缺陷 | 「ait-tui 有的 tab 是空的，但是其实是有历史，看一下是什么问题？」 | 已完成，`6695b43`；支持缓存优先读取（`allowCached`）再后台严格校验，严格校验失败保留缓存并在状态栏提示；同步修复上游 `ait-app`（`e637b6af5`） |
| 2026-12-19 | 功能 | 「复刻 ait 中在线服务的登录功能。」（覆盖 `DESIGN.md` 原「暂不实现在线 Hub 登录」的非目标） | 已完成，`c6b948e`；Normal 下按 `o` 进入，支持自动/中国大陆/海外/自定义入口、浏览器 PKCE 登录、节点注册与 `ait-hub-v1` WSS、在线主机列表、退出注销、过期提示与自动重连；已更新帮助与 `doc/keybindings.md`；远程会话/中继尚未接入 |
| 2026-12-19 | 问答 | 「ait-tui 我如何改变当前 tab 的标题？」 | 现状记录：暂无 TUI 改名入口；可通过 `agent.update.request`（`agentId` + `name`）或 `agent_update` 修改后按 `r` 刷新/等推送。用户未要求补 UI 入口 |
| 2026-12-19 | 文档 | 「现在要记录设计文档了，比如整体的按键系统设计，有一个统一的规范，记录到 doc 中。」 | 已完成，`edc01ae`；`doc/keybindings.md` 记录按键原则、分派优先级、各上下文按键表与新增按键约定，`doc/README.md` 建索引 |
| 2026-12-19 | 文档/交互 | 「? 快捷键帮助页面按照功能分组，分组和界面布局的位置对应，这样方便快速找到快捷键的用法。」 | 已完成，`86c0000`；帮助面板按界面区域分组：顶部 Tab 栏 → Sidebar → Timeline → 权限条 / Composer → 全局 → 弹窗，宽屏双栏、窄屏单栏，80×24 可见 |
| 2026-12-19 | 视觉 | 「assistant 这个文字高亮，看起来头晕，不要高亮」 | 已完成，`d83ab38`；去掉 Timeline 条目正文的背景色/下划线，仅选中条目角色标题前显示 `▌` 标记 |
| 2026-12-19 | 布局 | 「ait-tui 的标题：Ait TUI 部分太占空间，压缩成一行」 | 已完成；顶部 Header 由 3 行边框块压成 1 行，标题/地址/连接状态/数量/待审批角标同行，省出 2 行给对话区 |
| 2026-12-19 | 流程 | 「我和你说的所有关于 ait-tui 的需求，都需要记录成需求文档，方便未来回顾。」 | 已完成；建立本文件并在项目 `AGENTS.md` 写入维护规则，后续需求持续追加到本表 |
| 2026-12-19 | 交互 | 「创建新的tab时候太慢了，默认上次选择的agent。」 | 已完成；新建 Agent 弹窗默认沿用当前/上次 Agent 的 provider 与 model（有缓存直接用缓存模型），打开即聚焦 Prompt 并可用 `Ctrl+S` 提交，无需等 provider/model 列表返回 |
| 2026-12-19 | 交互 | 「tab 的顺序怎么移动？ 如果没有，加上」 | 已完成；`Alt+h`/`Alt+l`（或 `Alt+←/→`）在当前 Workspace 内左/右移动当前 Tab，顺序按 Workspace 保存在本地 `workspace_tab_order`，刷新列表不被更新时间打乱 |
| 2026-12-19 | 交互 | 「tab的快捷键为什么不用小写的hl? 更方便呀。还有加上tab rename的功能」 | 已完成；Tab 切换改为 `h`/`l`（`H`/`L` 仍兼容），移动改为 `Alt+h`/`Alt+l`；Normal 下 `R` 打开重命名弹窗，`Enter` 提交 `agent.update.request`（已加入握手能力），成功后更新标题并关闭弹窗，失败在弹窗内提示 |
| 2026-12-19 | 视觉 | 「agent不同状态是什么的颜色，在帮助里面显示一下。」 | 已完成，`07d4698`；`?` 帮助面板 Sidebar 分组新增「状态颜色」图例，按实际符号颜色展示 pending / running / idle / initializing / error / closed，与 `AGENT_STATUS_LEGEND` 共用映射；80×24 可见 |
| 2026-12-19 | 视觉 | 「tab上面的颜色呢？ 还有就是? 显示的格式再调整，颜色的提示分区，不要和快捷键在一起了」 | 已完成，`07d4698`；帮助弹窗底部独立「颜色图例」分区：Agent 状态符号颜色 + Tab 样式（选中青底黑字 / 未选中深色底 + 状态色），快捷键双栏压缩到 18 行以在 80×24 完整显示 |
| 2026-12-19 | 视觉 | 「tab 上面的圆圈什么意思？也加进去。」 | 已完成，`07d4698`；Tab 上的 `○` 表示 `idle`（空闲/未知，灰色；`◌` 为初始化）；颜色图例每个状态补充中文含义并拆成两行显示，80×24 仍完整可见 |
| 2026-12-19 | 视觉 | 「如果当前的agent正在工作，需要提示正在工作，比如一个动的提示。」 | 已完成；当前 Agent `status == running` 时 Timeline 标题显示绿色 `⠋ 正在工作…` 盲文旋转动画（120ms 帧，随本地 tick 更新），非运行状态不显示 |
| 2026-12-19 | 视觉 | 「正在工作的提示，放在框的左下方」 | 已完成；运行中提示从 Timeline 顶栏移到 Timeline 边框左下角（`Block::title_bottom`），顶栏恢复显示普通状态 `running` |
| 2026-12-19 | 视觉 | 「[You] and [Assistant] line 需要更醒目。当前agent会话完成的时候，我还需要滚动回去看自己输入了什么，看看怎么显示比较合适？」 | 已完成，`d2e81d5`；You/Assistant 头部改为彩色底黑字粗体徽标 + 角色色横线，正文左侧加角色色竖条（You 为 `┃`、Assistant 为 `│`）；Agent 非运行且非初始化时，Timeline 底部边框显示 `You: <最近一次用户输入>` 摘要 |
| 2026-12-19 | 交互 | 「ctl 加 return 可以暂存命令（类似ait的功能），实现它。」 | 已实现，工作区未提交；Insert 模式 `Ctrl+Enter` 在 Agent 运行中发送 `activeTurnBehavior: "queue"` 排队到下一轮并提示 `Message queued`，空闲时等同发送；帮助面板、`doc/keybindings.md` 与 README 同步更新 |
| 2026-12-19 | 文档 | 「readme里面快速开始放到前面，没人愿意看那么多东西。clone 然后 cargo run. 再写安装到系统的方法。」 | 已完成，工作区未提交；README 顺序调整为「简介/截图 → 快速开始（clone + cargo run）→ 安装到系统 → 功能 → 连接与配置 → 使用」 |
| 2026-12-19 | 交互/提示 | 「ctrl- enter need hint」 | 已实现，工作区未提交；Insert 模式 Composer 标题与底部状态栏均显示 `Ctrl+Enter 暂存` 提示，帮助面板同步展示 |
| 2026-12-19 | 安全/文档 | 「检查一下ait-tui是否有什么安全隐患。」「安全问题记录到文档中。」 | 已完成，工作区未提交；审查结论与 2 高 / 1 中 / 3 低风险清单记录在 [`security.md`](security.md)，问题均待修复；`doc/README.md` 已加索引 |
| 2026-12-19 | 功能 | 「如何创建新的workspace？」「帮助里面没写？」「需要实现。」 | 已实现，工作区未提交；Normal 下 `N` 打开 `New Workspace` 弹窗，支持 Directory 与 Worktree（Branch off / Checkout），提交 `workspace.create.request`（已加入握手 capabilities），成功后加入侧边栏并选中新 Workspace；帮助面板、`doc/keybindings.md`、README 同步更新 |
| 2026-12-19 | 功能 | 「ait-tui如何看使用情况？复刻 ait-app 里面的功能。」 | 已实现，工作区未提交；Normal 下 `u` 打开 `Usage` 弹窗，复刻 ait-app：`provider.usage.list.request` 展示每个 provider 的额度窗口/进度条/重置时间/余额/明细（`unavailable` 隐藏、`error` 保留 `lastSuccessful`），`provider.usage.ledger.request` 按 `provider/model/day` 展示 24h/7d/30d Token 历史合计与三张占比表；`t` 切换已用/剩余、`r` 强制刷新、`1/2/3`/`Tab` 切周期、`j/k`/滚轮/`g/G` 滚动；帮助面板、`doc/keybindings.md`、README 同步更新 |
| 2026-12-19 | 功能 | 「工作区也可以归档，类似ait-app的功能。」 | 已实现，工作区未提交；Normal 下 `A` 打开 `Archive Workspace` 确认弹窗（标题/Agent 数/警告与桌面版一致），`Enter`/`y` 确认后调用 `workspace.archive.request`（已加入握手 capabilities），成功后移除该 Workspace 及其 Agents 并选中邻位 Workspace，失败保留弹窗显示错误；订阅 `workspace.update` remove 同步本地清理；帮助面板、`doc/keybindings.md`、README 同步更新 |
| 2026-12-19 | 缺陷 | 「我是e490 ssh到 t14 , tmux 里面跑 ait-tui, 我如何paste文字进来？ cmd + v 不行。」 | 已实现，工作区未提交；根因：`handle_paste` 只处理 Online 回调与 NewWorkspace 弹窗，主 Composer 与 NewAgent Prompt 的粘贴被静默丢弃（tmux 3.8 bracketed paste 转发已实测正常）；现按当前可编辑字段分发：Insert 主 Composer 与 NewAgent Prompt 多行插入、Rename/Picker/NewWorkspace 单行插入、Normal 拒绝并提示按 `i`；新增 5 个测试，`doc/keybindings.md` 3.3 同步。重启 `ait-tui` 后生效 |
| 2026-12-19 | 布局 | 「在线服务如果登录了，显示在最顶上。」 | 已实现，工作区未提交；`online_header_visible`/`render_online_header`（`src/ui/mod.rs`）：登录完成后（Connecting/Online/Retrying）最上方单独一行显示 `● 在线服务 <账号名> │ <状态> │ 主机 <N> │ <center>`，状态色点与文案同 Online 弹窗口径；未登录与 SigningIn 中不显示、不占高；新增渲染测试断言顶行/header 次行顺序 |
| 2026-12-19 | 交互 | 「我当前登录了吗？没看到什么变化。点击connected要显示一下在线服务的信息，内容和ait的功能类似。」 | 已实现，工作区未提交；核查运行中 pane：跑的是新二进制但无顶行，故未登录在线服务（Header 的 `[Connected v0.3.21]` 仅本地 daemon WS 状态）；Header 状态段与在线顶行均可点击打开 Online 弹窗（`UiLayout.header_status`/`online_header` 记录矩形，`handle_left_click` 分派 `open_online_modal`），弹窗登录后信息按 ait-app `online-service.ts` 口径补齐：登录名、服务入口、当前连接地址、账号到期时间（未设显示永不过期）、状态（已登录在线服务/正在连接/正在恢复连接）、在线主机（N 台在线 · 共 M 台）及主机列表；新增点击+弹窗渲染测试 |
| 2026-12-19 | 缺陷 | 「我登录了，但是推出再进，就没有登陆了，请修复。」 | 已实现，工作区未提交；根因：登录 token 只在内存（`Access`），退出即丢，从未落盘；`client/exchange` 返回的是 30 天 user JWT 且无 refresh token，故持久化该 JWT 即可恢复：浏览器登录成功后以 0600 存 `~/.config/ait-tui/online-session.json`（center/token/到期/账号名/到期时间/installation/registration），启动时 `load_stored_session` 自动 `Account::resume` 复用并重连 Hub（过期/无效自动清除并回到未登录），显式退出登录（`x`）同步清除；新增会话往返/权限/过期与 mock 网关无浏览器恢复测试 |
| 2026-12-19 | 文档 | 「readme里面加上 https://blog.linjunhalida.com/ait-tui/ 的示例链接，放在截图下面。还有ait项目的地址：https://github.com/ait-app/ait。加好了之后 commit & push.」 | 已实现；README 截图下方新增「在线示例」与「Ait 项目」链接行 |
| 2026-12-19 | 问答/方案 | 「可以拷贝文件 paste到 ait-tui的输入框吗？」「思考一下可以实现吗？」 | 已实现，工作区未提交（详见 `.todo/2026-12-19-file-attachments.md`）：Normal 下 `f` 打开 Share File 弹窗，生成本地终端传输命令（剪贴板 macOS 版 + 通用 scp 版，OSC 52 自动复制），文件传到远端投递目录并稳定后按 Enter（或点击）确认附加到当前草稿，发送时图片 base64 内联、其余文件经 `file.upload.request` 二进制帧上传，失败自动恢复草稿；终端 paste 只能传文本、剪贴板图片本体进不来，须走「按路径附加」；协议现成——文件经 `file.upload.request` + 二进制帧（Begin/Chunk/End）上传得 `uploaded_file` 附件，图片（png/jpg/gif/webp）可 base64 内联到 `agent.message.send.request` 的 `images`；ait-tui 读本机字节上传，SSH 连远端 daemon 同样可用；触发方式定为快捷键弹窗（`f`），图片超限直接拒绝（不自动压缩）。补充 SSH+tmux 场景（ait-tui 跑在远端）：Finder 复制文件本体粘贴只能得到 Mac 本地路径文本、远端读不到，图片本体更无通道；须先 `scp` 到远端再按远端路径附加（或直接在消息里引用远端路径让 Agent 读），base64 文本粘贴解码为附件技术可行但不推荐；SSH 场景另有设想：ait-tui 按钮生成本地传输命令（OSC 52 进剪贴板）+ 远端 drop 目录监听，到达后自动成附件，一并记入同一 todo |
| 2026-12-19 | 缺陷 | 「登录拷贝的url太长，会截断」「url可以缩小点吗？」 | 已实现，工作区未提交；两条措施：1) 缩短 URL 本身——OAuth `state` 从 32 字节 hex（64 字符）改为 128 位 base64url（22 字符），URL 短 42 字符（`state_secret`，`src/online/auth.rs`）；2) 不再只依赖 OSC 52 拷贝——生成登录 URL 时以 0600 同步存 `~/.config/ait-tui/login-url.txt`（无尾换行），主循环随 URL 生命周期保存/清除，启动时清残留，弹窗展示完整 URL 并给出本地取回命令 `ssh <host> 'cat ~/.config/ait-tui/login-url.txt' \| pbcopy`（Linux 换 `wl-copy`/`xclip`）；新增 state 长度、URL 文件往返/权限、弹窗渲染（折行重组完整 URL + 取回命令）测试 |

| 2026-12-19 | 功能 | 「左边列表要和ait应用一样，看到全部主机的工作区列表」 | 已实现，工作区未提交；Hub 增加无窗口 `rpc` session 透传（open/accept/msg/close，断线不 resume、调用方重开），每个在线主机一个远程客户端任务说普通 daemon 协议，事件带 `host_id` 后按主机合并 workspace/agent 列表；侧边栏分组新增 Host 模式（本机在前、在线主机随后）；Agent/Workspace 的消息、取消、归档、模型等动作按所属主机路由；新增 Hub session mock 网关测试与远程列表合并/Host 分组测试 |

| 2026-12-19 | 功能 | 「工作区创建的时候，选择主机」 | 已实现，工作区未提交；New Workspace 弹窗新增 Host 字段（Tab 循环首位、←/→/空格/Enter 切换，打开时含本机与全部在线主机并默认当前 Workspace 所属主机），提交按所选主机路由 `workspace.create.request`（所选主机已离线则报错不发请求），成功结果按该主机入列并选中；粘贴只进文本字段；`doc/keybindings.md` 3.9 同步；新增字段切换与路由测试 |

| 2026-12-19 | 缺陷 | 「列表和当前主机重复了，去重」 | 已实现，工作区未提交；根因：本机 daemon 在在线主机列表里以自身节点再次出现，按 own_node（TUI 注册节点）排除不到它，Hub 远程 session 又把同一批工作区拉一遍；改按 `server_id` 去重——`HostInfo` 记录 server_id、本机 Connected 时记 `local_server_id`，主机注册表同步、远程任务 spawn、远程 Connected/列表/事件入口四处排除同 server_id 的节点；远程任务被回收（abort 无断开事件）时同步清除其记录防残留；新增 server_id 去重与记录清理测试 |

| 2026-12-19 | 布局 | 「列表显示主机名，暗色」 | 已实现，工作区未提交；侧边栏 Workspace 行在标题/项目后追加 ` · 主机名`（`SidebarWorkspaceItem.host_label`），未选中用 `DarkGray`、选中行用 `Gray` 保证高亮底可读；Host 分组模式分组头已显示主机名，行内不重复；窄宽度先截断主体、剩余不足时省略主机名；新增行渲染与状态分组测试 |

| 2026-12-19 | 布局 | 「顶部压缩成一行，不再提示ws地址，在线服务提示部分压缩」 | 已实现，工作区未提交；取消在线服务独立顶行，Header 合并为单行（`render_header` + `header_left_spans` / `online_service_spans`），去掉 daemon WebSocket 地址显示；登录后在线提示压缩为 `● 在线服务 <账号名> · Connected · 主机 N`（省略服务地址，账号名截 16 字符），该段与 `[Connected v…]` 仍可点击打开在线服务弹窗；窄屏（≤84 列）同一行内显示短状态与在线提示；更新顶行/点击测试 |

| 2026-12-19 | 布局 | 「现在2个connected, 本地connected没有必要显示这个词。在线服务这四个字改成 在线， 去掉connected」 | 已实现，工作区未提交；本地连接正常态只显示版本 `[v0.3.21]`（Connecting/Disconnected 保留文案）；在线提示改为 `● 在线 <账号名> · 主机 N`，在线状态不显示 Connected（仅 Connecting/Retrying 显示状态词，圆点颜色表状态）；更新顶行测试断言无 Connected/在线服务 |

| 2026-12-19 | 问答/现状 | 「我发现ait-tui当agent完成对话的时候，当前tab会跳转到完成的agent,是不是这样？」 | 仅问答/现状记录：不会主动切换选中 Agent（无完成时调用 `select_agent` 的代码）；观感来自未手动排序时 Tab 按 `updated_at` 降序排（`agents_in_workspace`），完成的 Agent 时间戳变新后挤到第一个位置、选中的 Tab 随之位移；用 `Alt+h/l` 调整过一次顺序后写入 `workspace_tab_order` 锁定显式顺序，不再被时间戳打乱 |
| 2026-12-19 | 交互/帮助 | 「? 里面 全局区域 应该放到左上」 | 已实现，工作区未提交；帮助面板左栏顺序改为「全局（任意位置）」置顶，随后顶部 Tab 栏 / 左侧 Sidebar / 权限审批条；主区 Timeline 移到右栏与 Composer/弹窗并列，两栏各 19 行，80×24 仍完整可见 |
| 2026-12-19 | 交互/输入 | 「输入框里面应该支持位置移动快捷键」「composer里面移动的键位要类似终端里面输入命令的键位」 | 已实现，工作区未提交（方案回退）：因 tmux 下 `Ctrl+B` 是默认 prefix 冲突，最终采用最初方案：`←/→` 左右字符，`↑/↓` 跨行保持显示列，`Ctrl/Alt+←/→`、`Alt+B/F` 按词，`Home/End`、`Ctrl+A/E` 行首尾，`Ctrl+Home/End` 全文首尾；不绑定 `Ctrl+B/F`、`Ctrl+P/N`，`Ctrl+B` 保持侧边栏显隐全局键；文档见 `doc/keybindings.md` 3.3 |
| 2026-12-19 | 视图/交互 | 「agent 输出太多，用户有时只想看对话部分」→ 新增只显示对话的视图模式：条目分为对话（user/assistant 消息）、关键事件（error/通知/权限/轮次失败取消，可压一行）与过程（工具调用、思考、todo、compaction 等）；对话模式下连续过程折叠为一行占位（如 `⋯ 12 个工具调用 · 3 段思考`），可选中按 Enter 展开/收起并按折叠段记录状态；运行中且最后一段为过程时占位行显示最新过程状态（如 `运行中: Bash cargo test`）；Normal 下 `v` 在全部/对话间切换（默认全部），Timeline 标题显示当前模式；渲染层用 `ProjectionCache` 投影 `Vec<Row>`（`Item(idx)`/`Collapsed{range,summary}`）不修改底层 timeline，前缀缓存仅重算最后一个 turn，滚动锚点按原始条目定位；帮助面板与 `doc/keybindings.md` 同步 |
| 2026-12-19 | 功能 | 「在 ait-tui 里复刻 ait 桌面/移动端的『计划（Schedules）』页面」（方案见 `schedules_tui_plan.md`，一期列表/详情/运行记录/暂停恢复/立即运行/删除，二期新建/编辑表单） | 已实现，工作区未提交；Normal 下 `S` 打开 `Modal::Schedules` 全屏弹窗：按主机路由 `schedule.list.request` 合并本机+在线主机计划并支持 `Tab` 主机过滤、状态推导/分桶/排序/中文文案与 `+` 加载更多；详情 `schedule.inspect.request` 展示完整 prompt/配置/最近 runs，Enter 跳转关联 Agent；`Space` 暂停/恢复、`R` 立即运行、`d` 二次确认删除、`r` 刷新；新建/编辑表单支持 Host/Workspace/Name/Prompt/once|every|cron/Target（新 Agent Provider/Model/cwd 或已有 Agent）/Max runs/Expires at/Run on create，编辑只提交变化字段，new-agent 配置走 `newAgentConfig`；协议能力加入 `CAPABILITIES`，新增 `src/schedules.rs`（DTO/推导/文案/表单 JSON 构造，含单测）与 `src/ui/schedules.rs`；帮助面板、`doc/keybindings.md` 3.13 与 README 同步 |

| 2026-12-19 | 功能 | 「ait-tui worktree update add agent window, can global search model by name across all the agents.」 | 已实现，工作区未提交（分支 `feat/global-model-search`，独立 worktree `.worktree/global-model-search`）；新建 Agent 弹窗新增全局模型搜索焦点 `ModalFocus::Search`：Provider / Model 加载时预取全部可用 provider 的模型缓存，输入模型名（匹配 provider / id / label，忽略大小写）跨全部 provider 过滤，结果行显示 `[provider] model`，↑/↓、滚轮、点击选择；Enter 或点击结果后自动切换对应 provider + model 并聚焦 Prompt；并发模型响应按 provider 隔离，不互相覆盖选中 provider 的模型列表；支持粘贴与鼠标点击搜索行/结果；New Agent 弹窗打开时默认聚焦 Search；帮助、`doc/keybindings.md`、测试同步更新 |

| 2026-12-19 | 功能 | 「worktree 开发bot相关功能，和ait的功能类似。」 | 已实现，工作区未提交（分支 `feat/workspace-bot`，worktree `.worktree/bot`）；新增 `src/bot.rs` 与 `src/ui/bot.rs`，复刻 ait Workspace Bot 核心：`b` 打开当前 Workspace Bot 弹窗，按主机能力路由并门禁（需握手 Bot 核心方法）；未设置时 Setup 选择 provider/model 创建（`bot.setup.request`），已设置时 Chat 显示内置对话与历史（`bot.conversation.open.request` 或暂停时 `bot.conversation.list.request`，历史 `bot.history.get.request`，轮询 `bot.turn.get` 更新待处理回合），支持发送（稳定 `messageId` 重试）、取消回合、暂停/恢复、重置对话（`bot.context.reset.request` 优先，回退 `bot.conversation.reset.request`）、设置视图改模型（`bot.update.request`）、编辑记忆（`bot.memory.get/update.request` + revision 防冲突）、查看权限预设/工具组与外部 Channel 列表、移除确认；支持多主机 `RequestTo` 路由；帮助、`doc/keybindings.md`、README、单元/渲染/输入测试同步更新 |

| 2026-12-20 | 布局/功能 | 「按B看全局的bots, 列出来所有的bot。b的界面不是全屏，而是替代右方。」 | 已实现，工作区未提交（分支 `feat/workspace-bot`）；`b` 的 Bot 界面改为在主区右栏渲染（保留侧边栏，点击侧栏 Workspace 切换并重新加载 Bot）；新增 `B` 全局 Bot 列表：跨本机与在线主机遍历全部 Workspace，每主机串行调用 `bot.get.request`，汇总非 retired Bot（active 优先，显示 Workspace/主机/状态/provider·model），`j/k` 选择、`Enter` 跳转对应 Workspace 并打开 Bot 右栏、`r` 刷新、`Esc` 关闭；不支持 Bot 的主机在列表提示；帮助、`doc/keybindings.md`、README、状态/输入/渲染测试同步更新 |

| 2026-12-20 | 布局/交互 | 「commit, 然后左方增加一行菜单，包括计划，bot，点击可以开启对应界面。」 | 已实现，工作区未提交（分支 `feat/workspace-bot`，已先提交 Bot 功能 `ce2d3b7`）；左侧 Sidebar 内容区顶部固定一行菜单 `计划` / `Bot`（`SidebarRenderResult` 记录按钮矩形，写入 `UiLayout.sidebar_schedules` / `sidebar_bot`），鼠标点击分别打开 Schedules 弹窗与当前 Workspace Bot 右栏（Bot 右栏打开时同样可点菜单切换），不随 Workspace 列表滚动；帮助、`doc/keybindings.md`、README、测试同步更新 |

| 2026-12-20 | 交互 | 「bot按键对应全局bot」 | 已实现，工作区未提交（分支 `feat/workspace-bot`）；Normal 下 `b`（`B` 同）改为打开全局 Bot 列表，Workspace Bot 右栏通过全局列表 `Enter` 或侧栏顶部 `Bot` 菜单打开；帮助、`doc/keybindings.md`、README 与输入测试同步更新 |

| 2026-12-20 | 交互 | 「改回： B全局，b当前workspace」 | 已实现，工作区未提交（分支 `feat/workspace-bot`）；Normal 下 `B` 打开全局 Bot 列表，`b` 打开当前 Workspace 的 Bot 右栏（侧栏 `Bot` 菜单与全局列表 `Enter` 保留）；帮助、`doc/keybindings.md`、README 与输入测试同步更新 |

| 2026-12-20 | 交互 | 「Bot 按钮 点击 是对应全局bot页面」 | 已实现，工作区未提交（分支 `feat/workspace-bot`）；侧栏顶部 `Bot` 菜单点击改为打开全局 Bot 列表（等同 `B`），`计划` 仍打开 Schedules；文档、测试同步更新 |
| 2026-12-20 | 交互/草稿 | 「worktree实现：当没有发送消息的时候，消息暂存属于每个单独的agent,而不是切换tab都是同样的暂存。」 | 已实现，工作区未提交（分支 `feat/per-agent-draft`，worktree `.worktree/per-agent-draft`）；`AppState` 新增 `agent_drafts: HashMap<String, AgentDraft>`（暂存文本 + 附件），`select_agent` 切换前把当前草稿暂存到旧 Agent、加载新 Agent 的草稿，Tab 切换（`h`/`l`）与 Workspace 切换都按 Agent 隔离互不串台；Agent 归档/移除、Workspace 归档、Host 断开、列表刷新移除 Agent 时清理对应草稿及附件临时文件；带文件上传失败时把消息与附件恢复到原 Agent 的草稿（即使已切到别的 Tab）；新增按 Agent 隔离、附件清理、失败恢复 3 个测试 |

| 2026-12-20 | 交互/视觉 | 「鼠标悬停可以点击的区域，对应区域要下划线表示可以点击」；随后改为「这种实现方式不是很好，思考一下还有其他更好的展示方式吗？」→「实现看看」 | 已实现，工作区未提交；改为渲染期统一样式 + 共享命中目标：`UiLayout.click_targets: Vec<ClickTarget>`（`ClickKind` + `Rect`）在每帧渲染时生成一次，点击分派（`handle_left_click`）与悬停解析（`AppState.hover_target`）共用同一份目标，不再重复命中逻辑也不再后处理 `Buffer`；展示采用「行/块/按钮暗色背景高亮（`HOVER_BG`）、文字控件下划线」：Header 状态/在线提示与 Composer 标题/model/thinking/mode/New Agent 搜索输入与 Initial Prompt 用下划线，Sidebar 顶部 `计划`/`Bot` 菜单、分组行、Workspace 行、Agent Tab/关闭 `×`/新建 `[+]`、Timeline 条目与折叠行、权限按钮、弹窗可选行（Online 入口/Picker 选项/New Agent 搜索/Provider/Model 行）用整行背景高亮；Bot 右栏保留侧栏菜单与 Workspace 行悬停；弹窗打开时被遮挡的主界面不响应悬停；新增悬停背景/下划线测试 |

| 2026-12-20 | 功能/体验 | 「new agent页面，agent和模型列表都要缓存起来，不然每次都要等刷新。后台刷新后才替代当前缓存的项目。」 | 已实现，工作区未提交；`AppState` 新增 `provider_list_cache: Option<Vec<ProviderInfo>>`（与已有 `provider_models_cache` 按 provider 缓存模型列表），打开 New Agent 弹窗时立即用缓存填充 Provider / Model 列表与全局模型搜索（不再进入加载态等待），同时发 `provider.available.list.request` 后台刷新；provider 响应到达后替换 provider 缓存与弹窗列表并保留选中 provider/模型，再对全部可用 provider 后台发 `provider.models.list.request`；模型响应成功后才替换对应 provider 缓存及当前模型列表（按模型 id 保持选中），失败时保留已有缓存与列表不显示错误；弹窗内切换 Provider 立即显示该 provider 的缓存模型并后台刷新（`new_agent_move_provider` / `new_agent_select_provider`）；新增缓存秒开与后台刷新替换、切换 provider 缓存等测试 |

| 2026-12-20 | 性能/交互 | 「优化鼠标悬停高亮（hover）导致的卡顿问题」 | 已实现，工作区未提交；`tui_loop` 增加脏检查（`needs_redraw`）与连续 `Moved` 事件非阻塞合并，被动鼠标事件仅 `hover_target` 变化才重绘；普通 `TimelineEntry { is_tool: false }` 保留点击选中但不再作为 hover 目标/highlight，仅工具条目与折叠段高亮；`Timeline` 增加 `revision`，`TimelineView.lines_cache` 缓存排版行（按 revision/len/width/mode/running/expanded/selected 失效），hover 仅作用于可见行拷贝，scroll/tick 复用缓存；`online_account.snapshot()`/`sync_remote_clients()` 改在启动、tick 与 online 动作后执行，不再随鼠标移动执行；新增事件脏检查、Timeline 缓存命中/失效与普通消息点击测试 |

| 2026-12-20 | 功能/交互 | 实现与 `ait` 一致的子 Agent（Subagent）行为：默认不弹出新 Tab，展示当前 Agent 的子 Agent 入口，点击/快捷键弹出列表选择打开，关闭子 Agent Tab 仅关闭视图不归档 | 已实现，工作区未提交；`AgentSnapshot` 新增 `parent_agent_id`（优先 `parentAgentId`，回退 `labels["ait.agent.parent-id"]` / `labels["paseo.parent-agent-id"]`）；`AppState` 新增 `open_subagent_tabs`、`is_workspace_root_agent`、`subagents_of`、`tab_agents_in_workspace`、`current_workspace_tabs`、`open_subagent`、`open_subagents_picker`、`close_agent_tab`，Tab 栏渲染/导航/重排/切换 Workspace 默认选中改用可见 Tab 列表，侧边栏状态仍用全量 `agents_in_workspace`；Composer 底部工具栏新增 `Subagents: N (X running) ▾` 控件（`ClickKind::ComposerSubagents` / `UiLayout.composer_subagents`，hover 下划线，点击或 Normal `c` 打开 `PickerKind::Subagent`），列表项带状态符号/`[status · provider]`/`[open]`/`[!]`，选中打开为带 `↳ ` 前缀的 Tab；关闭子 Agent Tab 仅移除 `open_subagent_tabs` 并切回父 Agent（不发 `Action::ArchiveAgent`），根 Agent Tab 仍归档；Agent 从列表移除时同步清理 `open_subagent_tabs`；帮助面板、`doc/keybindings.md` 与测试同步更新（协议解析回退、隐藏子 Agent 侧栏状态、跨 Workspace/孤儿 root、Composer 控件交互、列表打开、子/根 Tab 关闭策略） |

| 2026-12-20 | 布局/交互 | 将 Workspace Bot 页面从覆盖右侧的 `Modal::Bot` 改为与 `ait` 一致的 Workspace Tab 展示，快捷键 `b` 仍用于打开并跳转到当前 workspace 的 Bot Tab | 已实现，工作区未提交；`AppState` 新增按 workspace 存储的 `bot_tabs: HashMap<String, BotModal>` 与 `active_bot_workspace: Option<String>`，移除 `Modal::Bot`，每个 workspace 独立单例 Bot Tab（保留聊天/滚动/草稿，切换与 RPC 响应按 workspace/host/conversation 路由）；`b` 打开/跳转，`h/l`、`1-9`、点击 Tab 与 Bot Tab 循环切换，`Ctrl+W`/点击 `×`/中键仅关闭 Bot Tab 视图不发 `bot.remove`；右侧始终保留 Tab 栏并在下方渲染 Bot 或 Timeline；Chat 且未输入时 Bot 专属键与全局/Tab 键并存，输入与子视图按键由 Bot 独占；更新帮助、`doc/keybindings.md` 与测试 |
| 2026-12-20 | 缺陷 | 「我在 ait 页面上可以看到某条 assistant 消息，但是在 ait-tui 上面却没有看到这个消息，请修复。」 | 已实现，工作区未提交；根因：`Timeline::insert_entry` 与 `append_live` 仅按 `seq_start..=seq_end` 区间包含做去重，后台/长生命周期 `tool_call`（如 `377..=384`）会把中间的 `assistant_message`（`378..=383`）或并行 `tool_call` 误判为重复条目静默丢弃；新增 `covers_entry` 校验同类型与 `callId`/`messageId`/`turn_id` 后才判定覆盖，并补充单测 |

| 2026-12-20 | 交互 | 审核（review）快捷键已有 y/d 保持不动；Agent Tab 中每次 agent 返回内容、等待用户确认是否继续时，目前需按 `i` 进入输入再确认，增加 `y` / `d` 直接快速回复：`y` = 同意/继续（yes, continue），`d` = 拒绝/不继续（no, deny）；避免与文本输入冲突 | 已实现，工作区未提交（分支 `feat/agent-tab-yd-shortcuts`，worktree `.worktree/agent-tab-yd-shortcuts`）；Normal Agent Tab 无待审批且当前 Agent 处于等待确认（非 running/initializing/error/failed/closed）时，`y`/`d` 直接发送 `yes, continue` / `no, deny` 消息且不改动草稿；有待审批权限时仍走原 review 解析（含 `actions` 主动作 `selectedActionId`）；Insert/Modal/Bot Tab 不触发；Composer 标题/状态栏提示、帮助面板、`doc/keybindings.md`、README 与单元测试同步更新 |

## 维护约定

- 新增或变更需求时，先在表末追加一行（或更新原行状态），保留用户原话/核心意图与对应提交/文件。
- 状态写清：已实现（含 commit）、已实现未提交、未实现/待办、仅问答/现状记录。
- 设计细节放对应专题文档（如 `keybindings.md`），本文只保留需求与落点索引。
