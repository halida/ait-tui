#[derive(Clone, Copy)]
pub(crate) struct HelpSection {
    pub(crate) title: &'static str,
    pub(crate) entries: &'static [(&'static str, &'static str)],
}

pub(crate) const HELP_KEY_WIDTH: usize = 15;

pub(crate) fn help_left_sections() -> &'static [HelpSection] {
    static SECTIONS: &[HelpSection] = &[
        HelpSection {
            title: "全局（任意位置）",
            entries: &[
                ("Ctrl+Q / Ctrl+C", "退出 / 取消当前运行（无运行时退出）"),
                (
                    "Ctrl+K / /",
                    "全局搜索 / 命令面板（Normal·Modal；Insert Composer 中 Ctrl+K 删至行尾）",
                ),
                ("Ctrl+H", "历史面板（Normal；Insert Composer 中 Backspace）"),
                ("Ctrl+B", "折叠 / 展开侧边栏（Insert Composer 中光标左移）"),
                (
                    "Ctrl+W",
                    "关闭当前 Tab（Bot·子Agent 仅关视图；根 Agent 归档）",
                ),
                ("Tab / Shift+Tab", "焦点 侧栏 / 主区"),
                (
                    "焦点框",
                    "粗亮框+反色标题=当前焦点；Insert Composer 为绿色粗框（单一视觉焦点）",
                ),
                ("?", "打开 / 关闭帮助"),
                (
                    "Ctrl+,",
                    "打开 / 切换设置弹窗（需终端支持 CSI-u；Normal 可直接按 ,）",
                ),
            ],
        },
        HelpSection {
            title: "Normal 功能键",
            entries: &[
                ("q", "退出（Normal 模式）"),
                ("o/u/D/f", "在线服务 / 用量 / Git Diff / 分享文件"),
                ("S/B/b/K", "计划面板 / 全局 Bot 目录 / 当前 Bot Tab / 任务看板"),
                ("W", "回到默认 Workspace 工作区列表（关闭左栏面板）"),
                ("N / A", "新建 Workspace / 归档当前 Workspace"),
                (
                    "n / R",
                    "新建 Agent / 重命名当前 Tab（侧栏焦点时重命名 Workspace）",
                ),
                ("i / a", "进入 Composer 输入模式"),
                (",", "打开设置弹窗（宽屏双栏 / 窄屏单栏，应用本地设置）"),
                ("x / r", "取消运行 / 刷新列表与 Timeline"),
                (
                    "e / E（额度上限卡片显示时）",
                    "自动继续 / 指定本地时间（详见「额度上限自动继续」）",
                ),
                ("s / v", "侧栏分组 Status·Project·Host / Timeline 全部·对话"),
                ("m / t / M", "Model / Thinking / Mode 选择器"),
                ("c / C", "子 Agent 列表 / 上下文与费用详情"),
                (
                    "Q / 点击 Message queued [Q]",
                    "查看当前 Agent / Bot 排队消息详情（只读，多条列表/空态）",
                ),
                ("Ctrl+Y / 右上角 ID", "复制当前 Agent 完整 ID 到剪贴板"),
                (
                    "Y / [复制]",
                    "复制选中的 Assistant / Bot 回复原始 Markdown 内容（[复制] 位于时间左侧）",
                ),
                (
                    "y / d / p / P",
                    "同意·答题 / 拒绝 / 下一个审批 / 权限详情",
                ),
                ("z", "回退选中用户消息（Rewind）"),
                ("[ / ]", "选择上一条 / 下一条 Timeline 条目"),
                ("h / l · 1-9", "切换 Tab / 直达第 N 个 Tab"),
                ("Alt+h / l", "左 / 右移动当前 Agent Tab"),
            ],
        },
        HelpSection {
            title: "顶部 Tab 栏",
            entries: &[
                (
                    "h / l（H/L）",
                    "切换当前 Workspace 的可见 Tab（含 Bot / 文件 Tab）",
                ),
                ("Alt+h / l · Alt+←/→", "左 / 右移动当前 Agent Tab"),
                ("1-9", "直达第 N 个可见 Tab"),
                ("n / Ctrl+W", "新建 Agent / 关闭 Tab（Bot 仅关视图）"),
                ("↳ / c", "子 Agent Tab / 打开子 Agent 列表"),
                ("R", "重命名当前 Tab（Bot Tab 为重置确认）"),
                ("Space（Bot）", "暂停 / 恢复 Bot"),
                (
                    "中键 / ×",
                    "关闭 Tab（根 Agent 归档；Bot·子Agent 仅关视图）",
                ),
                ("滚轮 / 点击", "切换 Tab / 选中；点击 + 新建 Agent"),
            ],
        },
        HelpSection {
            title: "左侧 Sidebar",
            entries: &[
                (
                    "j/k · ↑/↓ · PgUp/PgDn",
                    "移动选中（10 项/页，首尾 clamp）",
                ),
                ("Enter", "聚焦 Timeline（各左栏面板有各自行为）"),
                ("R", "重命名当前 Workspace（选中工作区）"),
                ("s", "切换分组 Status / Project / Host"),
                (
                    "顶部菜单 工作区/任务/搜索/历史/计划/Bot",
                    "点击工作区回到默认列表；其余打开任务看板·Command Center / 左栏切换面板",
                ),
                (
                    "B",
                    "全局 Bot 目录（按最近对话/任务更新倒序；j/k · PgUp/PgDn · g/G · Enter · r · B/Esc）",
                ),
                (
                    "底栏 [ , 设置 ]",
                    "点击打开设置弹窗（始终位于左侧栏底部边框，不占额外行）",
                ),
            ],
        },
        HelpSection {
            title: "左侧栏面板：History（历史）",
            entries: &[
                ("j/k · ↑/↓ · PgUp/PgDn", "移动选择 / 翻页"),
                ("g/G · Home/End", "跳到首 / 尾"),
                ("Enter", "在右侧打开会话并聚焦 Timeline"),
                ("/ · Enter · x", "聚焦搜索 / 应用搜索 / 清除搜索"),
                (
                    "a / u / r",
                    "归档（运行中确认）/ 取消归档并打开 / 刷新",
                ),
                ("Tab / Shift+Tab", "循环主机过滤"),
                ("+ / =", "按主机 cursor 加载更多"),
                ("Esc / q / W", "关闭面板恢复 Workspace 列表"),
                (
                    "点击 / 滚轮",
                    "点击搜索框·行打开 / 左栏滚轮移动选择",
                ),
            ],
        },
        HelpSection {
            title: "左侧栏面板：Schedules（计划）",
            entries: &[
                (
                    "j/k · ↑/↓ · PgUp/PgDn",
                    "列表/详情选择或滚动（g/G · Home/End 首尾）",
                ),
                ("Enter", "进入详情；运行记录上跳到关联 Agent"),
                ("n / e / d", "新建 / 编辑 / 删除（左栏内确认）"),
                ("Space / R / r", "暂停·恢复 / 立即运行 / 刷新"),
                (
                    "Tab / Shift+Tab · + / =",
                    "主机过滤 / 已结束再加载 10 条",
                ),
                (
                    "Esc / q / S / W",
                    "关闭面板 / 返回列表 / 取消表单·删除确认 / 回到工作区列表",
                ),
                (
                    "表单 Tab / Shift+Tab",
                    "切换字段；←/→·↑/↓·Space·Enter 切选项；文本走编辑键",
                ),
                (
                    "表单 Ctrl+S / Ctrl+Enter / Alt+Enter",
                    "校验并提交",
                ),
                (
                    "表单 PgUp / PgDn",
                    "滚动表单内容（10 行，首尾 clamp）",
                ),
                (
                    "点击 / 滚轮",
                    "打开详情·运行记录 / 左栏滚轮滚动计划·详情·表单",
                ),
            ],
        },
        HelpSection {
            title: "额度上限自动继续（输入框上方卡片）",
            entries: &[
                (
                    "显示条件",
                    "当前 Agent 状态 error 且 runtimeInfo.extra.quotaFailure 有效；无设置开关；旧 daemon 无此字段不显示，缺 schedule 能力提示升级 aitd",
                ),
                (
                    "e",
                    "按默认时间（服务方重置 + 2 分钟）安排一次自动继续；列表未加载/加载失败/已有预约/提交中不重复发送",
                ),
                (
                    "E · 输入时间",
                    "有可靠重置时间时切换指定本地时间输入（YYYY-MM-DD HH:mm）；无重置时间直接显示输入框，Esc 收起",
                ),
                (
                    "输入时间中",
                    "字符/粘贴/编辑键输入（仅数字 - : 空格 T）；Enter 或 Ctrl+S 确认，Esc 返回",
                ),
                (
                    "x（仅已有预约）",
                    "取消自动继续预约；无预约时 x 仍为取消/停止当前 Agent",
                ),
                (
                    "r（列表加载失败）",
                    "重试 schedule.list.request；其他情况下 r 仍刷新列表与 Timeline",
                ),
                (
                    "鼠标",
                    "点击卡片按钮 [e]/[E]/[Enter]/[Esc]/[x]/[r]，hover 高亮；列表加载前/失败/提交中按钮受门禁",
                ),
                (
                    "失败 / 断开",
                    "创建·取消失败内联显示并保留编辑，可手动重试；不自动循环重试；断开清除并重新加载，到时未恢复不会循环",
                ),
                (
                    "Timeline 错误",
                    "带 quotaFailureId 的错误显示「因额度上限暂停」；选中后 Enter/Space 展开/收起原始错误说明",
                ),
            ],
        },
        HelpSection {
            title: "左侧栏面板：任务看板（Task Board）",
            entries: &[
                ("K / W", "打开 / 切换任务看板（左栏；K/Esc 或 W 回到工作区）"),
                ("j/k · ↑/↓ · PgUp/PgDn", "选择任务 / 翻页（g/G 首尾）"),
                ("Enter / o / 点击行", "直接跳转对应 Agent Tab（无详情页）"),
                ("x / Space / a", "停止 / 清除 attention / 归档确认"),
                ("Enter/y · Esc/n", "归档确认 / 取消"),
                ("/ · Tab · p · c · s · r", "搜索·主机·项目·子任务·排序·刷新"),
                ("点击 / 滚轮", "点击任务行跳 Tab / 左栏滚轮移动选中"),
            ],
        },
        HelpSection {
            title: "权限审批条（Timeline 下方）",
            entries: &[
                ("y / d / p", "同意·答题 / 拒绝 / 下一个待审批"),
                (
                    "y / d（等待确认）",
                    "快速回复 yes, continue / no, deny（不改草稿）",
                ),
                (
                    "P / Enter / 点击",
                    "打开权限详情 · Plan 卡片 · 多动作选择",
                ),
                (
                    "Question（! QUESTION）",
                    "y 打开答题表单；d 不直接拒绝，请在弹窗内作答/忽略",
                ),
            ],
        },
        HelpSection {
            title: "文件预览 Tab（只读 + 本地编辑）",
            entries: &[
                ("j/k · ↑/↓ · 滚轮", "垂直滚动"),
                ("PgUp/PgDn · Ctrl+U/D", "整页 / 半页滚动"),
                ("g/G · Home/End", "跳到文件顶部 / 底部"),
                ("← / → · w", "横向滚动（非折行）/ 切换软换行"),
                ("/ · : · n / N", "页内搜索 / 跳转指定行 / 上·下匹配"),
                (
                    "v / r / e",
                    "Markdown 渲染·源码 / 刷新 / 本地外部编辑器",
                ),
                (
                    "Ctrl+Y / [复制]",
                    "复制当前文件完整路径（Y 同效；右上角按钮，标题截断仍复制全路径；加载/错误/二进制也可用，无路径时提示）",
                ),
                ("Ctrl+W / ×", "关闭文件 Tab 并取消订阅"),
            ],
        },
        HelpSection {
            title: "弹窗：Picker（m/t/M/c，打字过滤）",
            entries: &[
                ("↑/↓ · PgUp/PgDn", "选择 / 翻页（10 项）"),
                ("j/k（仅 Subagent 列表）", "上/下移动选中，不进入过滤串"),
                ("输入文字 · Backspace", "过滤候选 / 删除过滤字符"),
                ("Enter / 点击行", "确认当前项"),
                ("Esc", "关闭"),
            ],
        },
        HelpSection {
            title: "弹窗：新建 Agent（n；分叉 F 复用）",
            entries: &[
                (
                    "Tab / Shift+Tab",
                    "焦点 Provider（分叉时为目标 Ait Agent）→ Model → Search → Prompt（分叉跳过 Prompt）",
                ),
                (
                    "↑/↓ · j/k · PgUp/PgDn",
                    "选择 Provider / 目标 Ait Agent（分叉，默认源 Agent，可选 guru 等）/ Model / 搜索结果",
                ),
                (
                    "Search 打字 / 点击结果",
                    "按模型名搜索当前 Provider 模型 / 选中；分叉按目标 Agent 的 provider 刷新并缓存模型",
                ),
                (
                    "Ctrl+S / Ctrl+Enter / Alt+Enter",
                    "提交（普通新建立即进占位 Tab 等启动；分叉先取上下文再创建）",
                ),
                (
                    "分叉 F / 点击 [F 分叉]",
                    "打开新建 Agent 弹窗 Fork 模式（需 agent.fork_context.request）",
                ),
                ("Enter / Esc", "进下一焦点 / Prompt 换行 / 取消关闭"),
            ],
        },
        HelpSection {
            title: "弹窗：重命名 Tab（R）",
            entries: &[
                ("Enter / Esc", "提交新标题 / 取消"),
                ("Esc / Ctrl+A/E/U", "行首行尾 / 清空（编辑键走 Composer）"),
            ],
        },
        HelpSection {
            title: "弹窗：重命名 Workspace（侧栏焦点 R）",
            entries: &[
                ("Enter / Esc", "提交新标题 / 取消（预填当前 Workspace 标题）"),
                ("Esc / Ctrl+A/E/U", "行首行尾 / 清空（编辑键走 Composer）"),
            ],
        },
        HelpSection {
            title: "弹窗：新建 Workspace（N）",
            entries: &[
                (
                    "Tab / Shift+Tab · ↑/↓",
                    "切换字段 Host/Kind/Path/Action/Branch/Base/Title（建议列表不占用 ↑/↓）",
                ),
                (
                    "←/→ · Space · Enter",
                    "切换主机·类型·Action；文本字段 Enter 下一字段",
                ),
                (
                    "Directory Path 输入",
                    "打开预填目录时直接列出其子目录；编辑时按父目录+末尾匹配列目录（directory.suggestions.request 防抖；仅目录；旧 daemon/离线/不存在时降级纯文本并提示）",
                ),
                (
                    "Path 建议：Ctrl+N / Ctrl+P · PgUp/PgDn · 滚轮",
                    "上下/翻页选择目录建议（点击行或 Enter 填入）",
                ),
                (
                    "Path 建议：Enter / 点击",
                    "填入所选目录并追加 / 进入下一层刷新（无候选时 Enter 仍为下一字段）",
                ),
                (
                    "Ctrl+S / Ctrl+Enter / Alt+Enter",
                    "提交创建（Directory / Worktree）",
                ),
                ("Esc / Enter(末字段且无候选)", "取消 / 创建"),
            ],
        },
        HelpSection {
            title: "弹窗：归档 Workspace（A）",
            entries: &[
                ("Enter / y", "确认归档（显示影响与 Agent 数）"),
                ("Esc", "取消并关闭"),
            ],
        },
        HelpSection {
            title: "弹窗：分享文件（f）",
            entries: &[
                (
                    "Enter / 点击窗口",
                    "文件到达后确认附加到当前草稿",
                ),
                ("Esc / 点击窗外", "关闭并清理投递目录"),
                (
                    "粘贴本地命令",
                    "自动复制传输命令；发送时图片内联其余上传",
                ),
            ],
        },
    ];
    SECTIONS
}

pub(crate) fn help_right_sections() -> &'static [HelpSection] {
    static SECTIONS: &[HelpSection] = &[
        HelpSection {
            title: "主区 Timeline",
            entries: &[
                ("j/k · ↑/↓", "上下滚动（Bot Chat 同）"),
                ("PgUp/PgDn", "翻页（按可见高度）"),
                ("g/G · Home/End", "跳到顶部 / 底部"),
                ("[ / ]", "选择上一条 / 下一条条目"),
                (
                    "Enter / Space",
                    "展开·收起思考、工具或过程段；无选中且有审批时 Enter 打开详情",
                ),
                ("v / r / x", "全部·对话视图 / 刷新 / 取消运行"),
                ("z / [z 回退]", "回退选中 user_message（Rewind，两步确认）"),
                ("F / [F 分叉]", "打开新建 Agent 弹窗的 Fork 模式（选工作区 Ait Agent/Model）"),
                (
                    "右上角 [Agent ID]",
                    "点击复制完整 Agent ID（窄终端截断显示，悬停 [Ctrl+Y]）",
                ),
                (
                    "标题行右侧",
                    "[复制]（时间左侧）· 回合耗时 · 结束时间 HH:MM（窄屏降级隐藏）",
                ),
            ],
        },
        HelpSection {
            title: "底部 Composer（输入区）",
            entries: &[
                ("i / a", "进入 Insert 输入模式"),
                (
                    "Enter / Alt+Enter",
                    crate::keyboard::COMPOSER_NEWLINE_HINT,
                ),
                (
                    "Tab",
                    "应用 /@ 补全或提示建议；草稿为空填入建议",
                ),
                (
                    "/ · @",
                    "斜杠命令补全（行首/空白后）/ 文件与目录引用补全",
                ),
                (
                    "↑/↓ · 滚轮 · Esc",
                    "补全候选移动 / 关闭补全；无补全 Esc 回 Normal",
                ),
                (
                    "m / t / M / c / C",
                    "Model / Thinking / Mode / 子Agent / 上下文费用（可点击底栏）",
                ),
                ("Ctrl+J", "运行中暂存消息到下一轮（空闲时发送）"),
                (
                    "Message queued [Q] / Q",
                    "点击底部提示或按 Q 查看当前排队消息详情",
                ),
                (
                    "Esc / Ctrl+A/E/U",
                    "返回 Normal / 行首·行尾·清空（连同附件）",
                ),
                (
                    "Ctrl+B/F · Ctrl+D/H",
                    "光标左/右移一字符 · 删光标处/前一个字符",
                ),
                (
                    "Ctrl+K",
                    "删除光标到行尾（行尾处删换行；文末无操作）",
                ),
                ("Alt+Backspace", "移除最后一个附件"),
                ("←→↑↓", "光标移动（宽字符按列；Home/End 行首尾）"),
                (
                    "Ctrl+←/→ · Alt+B/F",
                    "光标按词移动（Ctrl+Home/End 全文首尾）",
                ),
                ("粘贴", "Insert 多行粘贴保留换行；Normal 提示按 i"),
            ],
        },
        HelpSection {
            title: "Bot Tab（Chat / 设置 / 任务 / Setup）",
            entries: &[
                ("b / B", "打开当前 Workspace Bot Tab / 左栏全局 Bot 目录"),
                (
                    "Chat i/a · Enter · Alt+Enter · Esc",
                    "输入 / 发送 / 换行 / 退出",
                ),
                (
                    "Chat y/d · x · Space · c",
                    "快速回复 yes/no · 取消回合 · 暂停·恢复 · 子 Agent 列表",
                ),
                (
                    "Chat t/T · s · R · r",
                    "Bot 任务 / 设置 · 重置确认 · 刷新",
                ),
                (
                    "Chat v",
                    "Timeline 全部 / 对话模式（对话模式折叠工作区事件唤醒）",
                ),
                (
                    "Chat [ / ] · Enter / Space",
                    "选上/下一条 · 展开/收起折叠段（未选中折叠段时 Space 暂停 Bot）",
                ),
                (
                    "Chat Ctrl+Y · Ctrl+J · f",
                    "复制 Bot 会话 ID / 运行中暂存排队（`Message queued [Q]` 点击或 Q 看排队详情）/ 提示用 @ 引用文件",
                ),
                (
                    "Chat Y / [复制]",
                    "复制选中的 / 该条 Bot 回复原文（多条消息以空行连接，时间左侧）",
                ),
                (
                    "Chat Composer m/t/M/c/C",
                    "Model 编辑 / Thinking 切换（Bot）· Mode 由 Bot 设置管理 / 子Agent / 上下文（同底栏）",
                ),
                (
                    "Bot Tab Ctrl+W / ×",
                    "仅关闭 Bot Tab 视图并回到 Agent Tab",
                ),
                ("设置 Esc / q", "返回 Bot Chat"),
                (
                    "设置 j/k · PgUp/PgDn · g/G",
                    "滚动设置内容 / 翻页 / 首尾",
                ),
                (
                    "设置 e / w / m / a",
                    "编辑模型 / 切换唤醒范围 / 编辑记忆 / 添加可启动 Agent",
                ),
                (
                    "设置 Tab · 焦点内方向键/Space",
                    "聚焦通知唤醒范围 / 选定并保存（own/all）",
                ),
                (
                    "设置 [ ] · Enter/E · x/Delete · X",
                    "切换 Agent 配置 / 编辑 / 移除 / 清空旧授权",
                ),
                (
                    "设置 Space · 点击开关 · R · d · r · c · s · t",
                    "开启·关闭 Bot（`[✓] 开启 Bot` 开关，暂停/恢复）· 重置 / 移除 / 刷新 / 回对话 / 重载 / 任务",
                ),
                (
                    "Setup·编辑模型 Tab/Shift+Tab · ↑/↓ · PgUp/PgDn",
                    "切 Provider/Model/Search/唤醒范围 / 选择 / 翻页",
                ),
                (
                    "Setup·编辑模型 / · 打字 · 粘贴 · Ctrl+U",
                    "聚焦跨 Provider 模型搜索 / 多词过滤 / 清空（粘贴自动进搜索）",
                ),
                (
                    "Setup·编辑模型 Backspace · Enter · Ctrl+S/Enter/Alt+Enter · Esc",
                    "删字符 / 应用搜索·进入 Model·提交 / 提交 / 返回·关闭",
                ),
                (
                    "Tickets j/k·PgUp/PgDn·g/G · Enter · c · r · Esc/q",
                    "选择任务 / 打开详情 / 显示已关闭 / 刷新 / 返回",
                ),
                (
                    "TicketDetail j/k·PgUp/PgDn·g/G · w · r · Esc/q",
                    "滚动详情 / 回答阻塞问题 / 刷新 / 返回列表",
                ),
                (
                    "TicketDetail d / x / f / o",
                    "完成 / 取消（确认）/ 失败（确认）/ 重开；点击分配 Agent 跳转",
                ),
                (
                    "可启动 Agent Tab / Shift+Tab · ↑/↓·←/→·Space",
                    "切字段（含搜索）/ 切换选项或功能开关",
                ),
                (
                    "可启动 Agent / · 打字 · Ctrl+U",
                    "聚焦跨 Provider 模型搜索 / 多词过滤 / 清空（粘贴自动进搜索）",
                ),
                (
                    "可启动 Agent Enter · Ctrl+S/Enter/Alt+Enter · r · Esc",
                    "搜索确认·推进·保存 / 提交 / 重试功能加载 / 取消",
                ),
                (
                    "记忆编辑 Ctrl+S/Ctrl+Enter · Enter · Esc · 粘贴",
                    "保存 / 换行 / 返回 / 多行粘贴（最长 32 KiB）",
                ),
                ("确认弹窗 Enter/y · Esc/n", "确认移除或重置 / 返回设置"),
            ],
        },
        HelpSection {
            title: "弹窗：搜索 / 命令面板（Ctrl+K 或 /）",
            entries: &[
                (
                    "↑/↓ · Ctrl+P/N · Alt+j/k",
                    "选择结果（循环）",
                ),
                ("PgUp / PgDn", "结果翻页（10 项，首尾 clamp）"),
                ("Tab / Shift+Tab", "切换 [全部] / [文件] 范围"),
                (
                    "Enter / 点击行",
                    "执行 / 切换 Workspace·Agent·动作 / 打开文件 Tab",
                ),
                ("Ctrl+I", "选中文件向 Composer 插入 @路径 并进入 Insert"),
                (
                    "Backspace / Ctrl+U",
                    "删除过滤字符（空文件范围返回全部）/ 清空",
                ),
                ("Esc / Ctrl+K", "关闭弹窗回到原模式"),
                ("字符 / 粘贴", "输入搜索（多词匹配，最近使用本地持久化）"),
            ],
        },
        HelpSection {
            title: "弹窗：Usage（u，账号额度）",
            entries: &[
                (
                    "↑/↓ · j/k · Space",
                    "选择额度窗口 / 切换 pin 到底栏角标",
                ),
                (
                    "PgUp/PgDn · g/G · Home/End · 滚轮",
                    "翻页 / 首尾 / 滚动 3 行",
                ),
                ("r / t", "强制刷新 / 切换已用·剩余"),
                (
                    "1/2/3 · Tab ] · Shift+Tab [",
                    "历史周期 24h / 7d / 30d",
                ),
                ("Esc / q", "关闭弹窗"),
                ("点击底栏用度角标", "打开 Usage 详情（hover 高亮）"),
            ],
        },
        HelpSection {
            title: "弹窗：排队消息（Q / 点击 Message queued [Q]）",
            entries: &[
                (
                    "Q / 点击 Message queued [Q]",
                    "打开当前 Agent / Bot 排队消息详情（只读：内容、队列位置、目标与时间）",
                ),
                ("Esc / Enter / q", "关闭弹窗返回原界面"),
                (
                    "j/k · ↑/↓ · PgUp/PgDn · g/G · 滚轮",
                    "滚动 / 翻页（按可见高度）/ 首尾 / 滚动 3 行",
                ),
                ("点击弹窗外", "关闭弹窗"),
            ],
        },
        HelpSection {
            title: "弹窗：Context Usage（C，上下文与费用）",
            entries: &[
                ("C / 点击底栏右侧指示", "打开当前 Agent 上下文窗口与费用详情"),
                ("Esc / C / q / Enter", "关闭弹窗"),
                ("u", "关闭并切换到账号级 Usage 额度弹窗"),
            ],
        },
        HelpSection {
            title: "弹窗：Git Changes / Diff（D）",
            entries: &[
                ("Tab / Shift+Tab", "文件列表 ↔ Unified Diff"),
                (
                    "j/k · ↑/↓ · PgUp/PgDn · Ctrl+U/D",
                    "选文件 / 滚动 / 整页·半页",
                ),
                ("g/G · Home/End", "首尾文件 / Diff 顶底"),
                (
                    "Enter / l / → · h / ←",
                    "进入 Diff·右滚 / 左滚·最左回文件",
                ),
                ("[ / ]", "任意焦点切换上 / 下一个文件"),
                (
                    "m / w / W / r",
                    "比较模式 / 忽略空白 / 软换行 / 刷新",
                ),
                (
                    "Esc / q / 点击窗外",
                    "关闭；点击文件行·按钮·Diff 区，滚轮按区域滚动",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：帮助（?）",
            entries: &[
                (
                    "j/k · ↑/↓ · PgUp/PgDn",
                    "滚动帮助内容 / 翻页（两栏同步）",
                ),
                ("g/G · Home/End", "跳到帮助顶部 / 底部"),
                ("滚轮 / 点击", "滚轮滚动 3 行 / 任意点击关闭"),
                ("Esc / ? / q / Enter", "关闭帮助"),
            ],
        },
        HelpSection {
            title: "弹窗：Question（Agent 提问表单，y）",
            entries: &[
                (
                    "↑/↓ · j/k · Space · 1-9 · Enter",
                    "选项移动 / 切换 / 快速选择 / 进 Other·跳题·提交",
                ),
                ("Tab / Shift+Tab", "多题切换；单题有 Other 时切入文本"),
                (
                    "文本：字符·粘贴·编辑键 · Enter · Ctrl+Enter/Ctrl+S",
                    "编辑 / multiline 换行或提交 / 提交",
                ),
                ("d / Ctrl+D", "Dismiss / Skip"),
                ("PgUp/PgDn · 滚轮", "滚动问题内容"),
                (
                    "Esc / 点击窗外",
                    "保存草稿并关闭（有选项时 Esc 退回选项）",
                ),
                (
                    "超时不确定态 r / Enter / d / Esc",
                    "刷新状态 / 重试 / Dismiss / 保存关闭",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：Permission Details（P，Plan 与多动作）",
            entries: &[
                (
                    "↑/↓ · ←/→ · Tab / Shift+Tab",
                    "在全部动作按钮间循环选中",
                ),
                ("Enter / 1-9", "提交高亮动作 / 直接提交第 N 个动作"),
                ("y / d", "主 allow / 次主 deny"),
                (
                    "j/k · PgUp/PgDn · g/G · 滚轮",
                    "滚动详情正文（Plan / diff / 命令 / JSON）",
                ),
                ("Space", "折叠 / 展开 Plan 卡片"),
                ("p/] · P/[", "下一个 / 上一个待审批队列（跨 Agent）"),
                ("r", "检查状态（uncertain 时刷新）"),
                (
                    "Esc / q / 点击窗外",
                    "关闭；点击动作·Plan 标题·[r] 检查状态",
                ),
            ],
        },
        HelpSection {
            title: "弹窗：Rewind（z，消息级回退）",
            entries: &[
                (
                    "↑/↓ · j/k · PgUp/PgDn · g/G · 滚轮",
                    "选择回退模式（conversation / files / both）",
                ),
                ("1-3 / Enter / 点击选项", "选择模式并进入二次确认"),
                (
                    "确认：Enter / y / 点击确认",
                    "提交 agent.rewind.request（pending 锁定）",
                ),
                ("确认：Backspace / n / 点击返回", "返回模式选择"),
                ("Esc / 点击取消或窗外", "关闭弹窗（非 pending）"),
            ],
        },
        HelpSection {
            title: "弹窗：Online Service（o）",
            entries: &[
                (
                    "↑/↓ · j/k",
                    "切换入口（自动 / 中国大陆 / 海外 / 自定义）",
                ),
                (
                    "Tab / Shift+Tab",
                    "切换本地浏览器回调 / 远程粘贴回调模式",
                ),
                (
                    "e / Enter / 点击",
                    "编辑自定义地址 / 登录当前入口 / 选择入口",
                ),
                ("自定义地址 Enter / Esc", "提交地址 / 返回入口选择"),
                ("Ctrl+Y", "复制登录 URL 到剪贴板（生成时自动复制）"),
                (
                    "远程回调 粘贴 URL + Enter",
                    "提交重定向 URL（带 code/state）",
                ),
                ("x / Ctrl+X", "取消登录 / 退出登录（已登录）"),
                ("PgUp / PgDn", "滚动在线主机列表 / 长 URL"),
                ("Esc", "关闭弹窗 / 返回"),
            ],
        },
        HelpSection {
            title: "弹窗：设置（, / Ctrl+,）",
            entries: &[
                (
                    ", · Ctrl+, · Command Center · 侧栏 [ , 设置 ]",
                    "打开设置；弹窗内非搜索/编辑态按 , 或 Esc 关闭（保留原模式与草稿）",
                ),
                (
                    "Tab / Shift+Tab · h / l · Enter",
                    "宽屏左栏分组 ↔ 右栏详情；Enter 进入详情；窄屏 Enter 进入单栏详情、Esc/Backspace 返回分组",
                ),
                (
                    "j/k · ↑/↓ · PgUp/PgDn · g/G",
                    "移动分组/设置项（只读行跳过）/ 翻页 / 首尾",
                ),
                (
                    "/ · 搜索输入 · ↑/↓ · Enter · Esc",
                    "跨分组模糊搜索标题/说明/关键词；↑/↓ 选结果，Enter 跳转聚焦，Esc 清空退出",
                ),
                (
                    "Enter / Space · ←/→",
                    "切换开关、执行动作、编辑文本/多行文本；枚举 ≤3 项直接循环，>3 项 Enter 打开选择子层",
                ),
                (
                    "选择子层：↑/↓ · 输入过滤 · Enter · Esc",
                    "实时预览 / 过滤选项 / 确认 / 还原上次值",
                ),
                (
                    "单行文本：Enter · Esc",
                    "进入行内编辑 / 保存校验；Esc 放弃还原（支持粘贴）",
                ),
                (
                    "多行文本：Ctrl+S · Enter · PgUp/PgDn · Esc",
                    "保存 / 换行 / 滚动 / 取消（支持多行粘贴）",
                ),
                (
                    "确认条：Enter/y · Esc/n",
                    "确认破坏性动作（重置本地设置、退出在线登录、重启主机守护进程）/ 取消",
                ),
                (
                    "r · H",
                    "刷新当前主机配置/状态、元数据配置与模型目录、Provider 快照（refresh 回退 get）、Usage 额度/历史或重试失败项 · 切换设置页主机（HostPicker；也可点击主机选择行）",
                ),
                (
                    "主机设置：Space/Enter · ←/→ · 文本",
                    "Host 分组（概览/智能体/元数据/工作区/提供方/使用情况）热生效保存；旧 daemon 缺能力灰显提示升级 aitd；失败自动回滚",
                ),
                (
                    "元数据 / 提供方 / 使用情况",
                    "元数据：模型选择模式（自动/手动）与首选模型跨 Provider 搜索（仅手动显示，模型目录 [刷新目录]）；提供方：按 需要处理/可用/未安装 分组，Space 切换启停（providerConfiguration=false 只读）、Enter 打开 Provider 诊断（Ctrl+Y 复制/e 导出/r 重试）；使用情况：按所选主机路由 provider.usage.list/ledger 摘要，←/→/Space 切 24h/7d/30d 并重查，[刷新额度]/[刷新历史]，本机可 [打开用量弹窗]",
                ),
                (
                    "诊断报告：Ctrl+Y · e · r · Esc",
                    "复制报告（本地 CLI / tmux / OSC 52，失败有提示）· 导出 /tmp/opencode 或 $TMPDIR · 重试 · 返回",
                ),
                (
                    "外观：主题 · 语法 · 提示",
                    "配色主题 default/light/ansi/high-contrast（NO_COLOR 非空时强制无色降级且只读）、two-face 代码高亮主题、悬停快捷键提示；切换立即生效并失效渲染缓存",
                ),
                (
                    "编辑器：Markdown · Git Diff",
                    "Markdown 默认预览（渲染/源码，新开文件 Tab 生效）；Git Diff 默认比较模式/忽略空白/软换行（下次按 D 生效）",
                ),
                (
                    "通知（P1）",
                    "启用终端通知（默认关闭）/ 方式 BEL·OSC 9·OSC 777·both / 待审批·出错·回合完成事件 / 发送测试（3 秒防抖；tmux 需 allow-passthrough）",
                ),
                (
                    "鼠标",
                    "点击搜索框/分组/设置项/选项/确认按钮；点窗外关闭（编辑/确认态不误关）；滚轮按区域滚动",
                ),
            ],
        },
    ];
    SECTIONS
}

/// All help sections in display order (left column then right column). The
/// Settings Shortcuts section reuses this exact data source instead of
/// duplicating the key table.
pub(crate) fn all_help_sections() -> Vec<HelpSection> {
    help_left_sections()
        .iter()
        .chain(help_right_sections())
        .copied()
        .collect()
}

