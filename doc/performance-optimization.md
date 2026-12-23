# ait-tui 性能优化实现与实测

日期：2026-12-23。分支：`perf/acceleration`。结论：低风险实现有界服务端事件批处理与绘制合流，并将时间线整表重建改为按 entry 渲染块局部更新；在 2000 条长历史 synthetic 时间线上，连续 delta / 选择移动的“状态更新 + 绘制”耗时下降 7–36 倍，突发 200 条 delta 的绘制次数从 200 次合并为 2 次。空闲无变化时不重绘的既有行为保持不变。

## 实现范围

### 1. 有界事件批处理与绘制调度（`src/main.rs`）

- 服务端事件 FIFO 批量处理：每轮最多 64 条或 4ms（`CLIENT_EVENT_BATCH_MAX` / `CLIENT_EVENT_BATCH_BUDGET`），超限事件留在 channel 下一轮处理，不丢弃、不重排；channel 断开仍退出循环。
- 绘制合流：流式事件触发的重绘延迟到距上次绘制至少 16ms（`STREAM_DRAW_COALESCE`）；键盘、鼠标点击/悬停变化、paste、resize、tick 动画和 online 变化仍请求立即重绘。状态立即更新，不等待绘制。
- 输入优先：主 `select!` 使用 `biased;` 把终端输入放在首位；批处理循环受条数与时间预算约束，避免输入饥饿。
- 后台事件标脏过滤：仅针对非当前选中 Agent 的纯 timeline delta（`agent_stream` 的 `timeline` 事件、`agent.timeline.append/replacement`）跳过重绘请求；状态仍完整应用，其他事件/RPC 结果/在线状态变化保持原有重绘行为。
- 复用既有 120ms tick 的 `tick_needs_redraw` 门禁与 `has_active_animation`，空闲仍不产生无效重绘。

### 2. 时间线局部块缓存（`src/ui/timeline.rs`、`src/state/timeline.rs`）

- 每个 entry 渲染块拆成 **header** 与 **body** 两个缓存键：选择高亮、回退/分叉按钮、turn 元信息只影响 header；Markdown/正文解析只影响 body。选择移动只重建新旧两个 header，历史 body 直接复用。
- 折叠段是独立的 header 块，展开后的子 entry 各自成块，继续复用；行偏移与点击元信息由块前缀偏移计算，只对可见视口克隆 `Line`。
- 流式 delta 只更新末尾 entry 的 body（Markdown 仅重解析该条）和必要的 header；按行顺序快速复用旧块，只有行结构变化才退回 HashMap 匹配。
- `Timeline` 维护与 `entries` 同步的每 entry 内容版本（`entry_versions` / `entry_versions_revision`），正常路径不再每帧哈希全部内容；测试等直接改 `entries` 且 bump `revision` 时自动回退哈希，不丢更新。
- turn 结束元信息按 `(entries_revision, running)` 缓存，选择和滚动帧不重复解析时间戳。
- 布局快速路径：内容 revision、宽度、模式、运行态、展开集合、选择状态、折叠选择、按钮可用性、外观选项均未变时直接复用整份缓存（滚动/悬停/空闲帧成本与优化前同量级）。
- 宽度、模式、主题（设置层清空缓存）、折叠、运行态、选择、内容 revision 变化仍按语义失效；滚动锚点、折叠段键、文件链接扫描、rewind/fork 徽标和点击热区保持原逻辑。

### 3. 状态层只在实际变化时失效（`src/state/timeline.rs`）

- `append_live` 仅在条目确实变化时递增 `revision`：覆盖重复、同内容替换/同状态工具更新不再使渲染缓存失效。
- 工具生命周期更新保持“同 callId 最新状态覆盖 + seq 范围合并”；流式文本合并、乱序插入排序、epoch 替换、分页合并与 2000 条截断语义不变；截断时删除同步的 entry 版本。
- 已排序时跳过排序；重复检测无重复时跳过去重分配。

## 实测口径

- 构建与测试：`ait-helper/scripts/remote-build.sh` 委托 amd 编译/检查，`cargo test --release --locked` 的 ignored perf 测试二进制拉回本机（T14）运行；固定 synthetic 数据集与终端尺寸，`TestBackend` 测量。
- 数据：2000 条混合历史（user/assistant 各带 Markdown、reasoning、tool_call、todo；其中 800 条消息走 Markdown 渲染），分别测 80×24 与 160×48。每项为 120 次（滚动 240 次，冷启动 5 次）状态更新 + `ui::draw` 的中位数（3 轮运行）。
- 命令：
  ```bash
  cargo test --release --locked --test-threads=1 -- --ignored --nocapture perf_
  ```
- 局限：测量的是绘制完成耗时，不等于屏幕实际显示延迟；未包含真实 daemon 网络事件速率与真实终端写回；批处理场景用 `VecDeque` 模拟队列但直接调用生产 `EventBatchBudget` / `RedrawScheduler`。

## 优化前后指标（release，中位数 µs/op）

| 场景 | 优化前 | 优化后 | 变化 |
|---|---:|---:|---:|
| 连续 delta 80×24 | 8362.8 | 558.2 | **15.0× 加速** |
| 连续 delta 160×48 | 6192.0 | 703.9 | **8.8× 加速** |
| 选择移动 80×24 | 8264.6 | 232.1 | **35.6× 加速** |
| 选择移动 160×48 | 6127.1 | 389.7 | **15.7× 加速** |
| 对话折叠模式 delta 160×48 | 5080.0 | 693.3 | **7.3× 加速** |
| 滚动 80×24 | 76.7 | 78.3 | 基本持平（-2%） |
| 键盘响应 80×24 | 75.0 | 75.5 | 基本持平 |
| 后台事件（仅绘制）80×24 | 73.1 | 75.3 | 基本持平；主循环对非选中 Agent timeline delta 跳过重绘 |
| 2000 条冷启动布局 80×24 | 7611.2 | 7979.4 | 基本持平（初始仍需一次全量布局） |
| 200 条连续 delta 突发（旧逻辑逐条绘制） | 8196.4 µs/条 ×200，200 次绘制 | 新批处理 11.4 µs/条，2 次绘制 | 总计约 **700×** 加速 |
| 200 条后台 timeline delta | 逐条绘制约 73 µs/条 | 选择性标脏 1.7 µs/条，0 次绘制 | 约 **43×** 加速 |

补充缓存计数：

| 场景（120 次） | 优化前 Markdown 未命中 | 优化后 Markdown 未命中 |
|---|---:|---:|
| 连续 delta 80×24 | 96800 | 920（初始 800 + 每次尾部 1） |
| 选择移动 80×24 | 96800 | 800（选择不再重解析） |
| 对话折叠 delta 160×48 | 96800 | 920 |

## 已知限制

- 冷启动长历史仍需一次性构建全部行块与 Markdown（~8ms/2000 条），未做虚拟化/后台预布局。
- 连续 delta 仍为 O(历史条数) 扫描（重复检测、块键比较、turn 元信息重算）；实测尾部更新约 0.56ms/80×24 帧，在 16ms 合流窗口下 CPU 占比有限，若后续历史更长可再做增量 turn/索引。
- 宽度或主题切换仍全量重建（语义要求），但不会误触发在普通选择/流式帧。
- 日志文件（`--log-file`）仍按事件同步写入；本次未测到其阻塞，保留原行为。
- 后台无变化重绘过滤只覆盖纯 timeline delta；其余后台 RPC/事件与 120ms 轮询仍保持原有标脏策略。
- 未更换 TUI 框架、未引入渲染线程。

## 回归与测试

- 新增 `src/perf_tests.rs` 可重复 release 性能测试（10 项，默认 ignored）。
- 新增测试覆盖：事件批处理时间/条数预算、绘制调度合流与输入优先、后台 timeline 标脏过滤、`append_live` 重复/乱序/工具生命周期/2000 条截断/epoch 替换的 revision 与版本一致性、160 条历史下选择移动不重解析 Markdown、流式 delta 只重解析尾部、重复 delta 不失效缓存、宽度切换全量重建。
- 既有测试继续覆盖：分页/epoch、工具更新、折叠与滚动锚点、主题/宽度切换、文件链接命中、fork/rewind 徽标与点击。
- 通过：`rustfmt --edition 2024 --check src/perf_tests.rs`、`cargo test --locked`（645 passed，10 ignored perf tests）、`cargo clippy --locked --all-targets -- -D warnings`。
- 格式说明：新增代码按 rustfmt 1.11 风格编写；`cargo fmt --all -- --check` 在当前 `master` 基线即失败（历史文件如 `src/ui/tests.rs` 整文件缩进、多处换行与 rustfmt 1.11 不一致），本次未提交全仓格式化以免混入无关改动。
