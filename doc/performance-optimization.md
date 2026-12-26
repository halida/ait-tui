# ait-tui 性能优化实现与实测

日期：2026-12-23。分支：`perf/acceleration`。结论：实现有界服务端事件批处理、有界公平调度与绘制合流，并将时间线整表重建改为按 entry 渲染块局部更新；在 2000 条长历史 synthetic 内存渲染测试中，连续 delta / 选择移动的“状态更新 + TestBackend 绘制”耗时下降 7–36 倍，synthetic 队列突发 200 条 delta 的模拟绘制次数从 200 次合并为 2 次。上述数字是进程内渲染/布局吞吐指标，不是端到端交互延迟或屏幕显示延迟；空闲无变化时不重绘的既有行为保持不变。

## 实现范围

### 1. 有界事件批处理与绘制调度（`src/main.rs`）

- 服务端事件 FIFO 批量处理：每轮最多 64 条或 4ms（`CLIENT_EVENT_BATCH_MAX` / `CLIENT_EVENT_BATCH_BUDGET`），超限事件留在 channel 下一轮处理，不丢弃、不重排；channel 断开仍退出循环。
- 绘制合流：流式事件触发的重绘延迟到距上次绘制至少 16ms（`STREAM_DRAW_COALESCE`）；键盘、鼠标点击/悬停变化、paste、resize、tick 动画和 online 变化仍请求立即重绘。状态立即更新，不等待绘制。
- 有界公平调度：tick 改为显式 `next_tick` 期限，循环顶部一旦到期优先执行；等待事件使用 `fair_select` 的真实 tokio `select!`，连续终端输入达到 8 条（`MAX_CONSECUTIVE_INPUT`）后下一次等待切换为 deadline/online/server 优先顺序，随后恢复输入优先。因此持续服务端流不会饿死到期 tick/draw 期限，持续终端输入也不会饿死 tick/draw 期限、在线更新或服务端事件；若其他分支都未就绪，仍会立即处理输入。批处理循环受条数与时间预算约束。
- 后台事件标脏过滤：仅针对非当前选中 Agent 的纯 timeline delta（`agent_stream` 的 `timeline` 事件、`agent.timeline.append/replacement`）跳过重绘请求；状态仍完整应用，其他事件/RPC 结果/在线状态变化保持原有重绘行为。
- 复用既有 120ms tick 的 `tick_needs_redraw` 门禁与 `has_active_animation`；tick 采用到期跳帧（Skip）语义并保证在持续队列流/输入流下执行，空闲仍不产生无效重绘。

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
- 命令（`--test-threads` 是 libtest 参数，必须放在 `--` 之后）：
  ```bash
  cargo test --release --locked -- --ignored --nocapture --test-threads=1 perf_
  ```
- **指标性质（重要）**：
  - 全部数字都是进程内 synthetic 渲染/布局吞吐：包含脚本列出的状态变更 + `ui::draw` 写入 `TestBackend`，不是端到端用户感知延迟、真实终端输入循环、真实 daemon 网络事件速率或屏幕实际显示延迟。
  - “按键处理+整帧绘制”仅调用 `ui::input::handle_key` 后调用 `ui::draw`，不经过真实终端事件循环/调度；不能称为真实输入延迟。
  - 200 条 delta 突发是 synthetic 队列吞吐：用预填 `VecDeque` + 生产 `EventBatchBudget` / `RedrawScheduler` 模拟，旧循环逐条绘制也是 synthetic 模拟；不是端到端交互提速。真实 `tokio::select!` 调度的公平性由 `src/main.rs` 的 async channel 回归测试单独验证，而非由该吞吐数字代表。
  - 特别注意：`synthetic_batched_queue_throughput` 的 `processing_ms` / `processing_us_per_op` 不包含 16ms 合流等待——测试末尾为保证测完最终绘制，直接把未来 deadline 传给 `scheduler.take_due(deadline)` 立即绘制而不实际 sleep。因此“处理耗时比”只是不含等待的合成处理/绘制工作量比，**不能作为完成延迟**。同一测试另行输出 `simulated_completion_ms` / `simulated_completion_us`：把 final draw 的合流等待（`simulated_wait_ms`）和最终绘制工作计入，模拟从事件入队到最终帧绘制完成的延迟；它仍是合成 in-process 模型，不是端到端交互延迟。

## 优化前后指标（release，中位数 µs/op）

| 场景 | 优化前 | 优化后 | 变化 |
|---|---:|---:|---:|
| 连续 delta 80×24 | 9075.8 | 637.2 | **14.2× 加速** |
| 连续 delta 160×48 | 6807.7 | 821.8 | **8.3× 加速** |
| 选择移动 80×24 | 9097.1 | 277.7 | **32.8× 加速** |
| 选择移动 160×48 | 6678.2 | 487.2 | **13.7× 加速** |
| 对话折叠模式 delta 160×48 | 5942.7 | 764.5 | **7.8× 加速** |
| 滚动 80×24 | 82.8 | 77.2 | 基本持平 |
| 按键处理+整帧绘制（synthetic，仅 handle_key+draw）80×24 | 84.0 | 76.0 | 基本持平 |
| 后台事件（synthetic state+draw 单帧）80×24 | 80.5 | 79.7 | 基本持平；主循环对非选中 Agent timeline delta 跳过重绘 |
| 2000 条冷启动布局 80×24 | 8827.1 | 9502.9 | 约 8% 波动内基本持平（初始仍需一次全量布局） |
| 200 条连续 delta 突发（synthetic 队列吞吐；旧逻辑逐条模拟绘制） | 8996.0 µs/条 ×200，200 次模拟绘制（总约 1.8 s） | processing：17.8 µs/条 ×200（总 3.55 ms），2 次模拟绘制；simulated completion：17.35 ms（含 13.80 ms 合流等待） | processing 比约 505×（不含等待，**不是完成延迟**）；simulated completion 比约 104×（仍为合成模型） |
| 200 条后台 timeline delta（synthetic 队列标脏） | 逐条绘制约 80.5 µs/条 | 选择性标脏 1.5 µs/条，0 次绘制 | 约 **54×** 合成队列吞吐（非端到端） |

> 口径提醒：上表 synthetic 突发行中 `processing` 未包含 16ms 合流等待，直接把未来 deadline 传给 `scheduler.take_due(deadline)` 立即执行最终绘制；该比值只代表不含等待的处理/绘制工作量，不代表完成延迟。`simulated completion` 才计入合流等待，用来估算“事件入队到最终帧绘制完成”的合成延迟，也不是真实终端/daemon 的端到端延迟。

补充缓存计数：

| 场景（120 次） | 优化前 Markdown 未命中 | 优化后 Markdown 未命中 |
|---|---:|---:|
| 连续 delta 80×24 | 96800 | 920（初始 800 + 每次尾部 1） |
| 选择移动 80×24 | 96800 | 800（选择不再重解析） |
| 对话折叠 delta 160×48 | 96800 | 920 |

## 已知限制

- 冷启动长历史仍需一次性构建全部行块与 Markdown（~8ms/2000 条），未做虚拟化/后台预布局。
- 连续 delta 仍为 O(历史条数) 扫描（重复检测、块键比较、turn 元信息重算）；实测尾部更新约 0.64ms/80×24 帧，在 16ms 合流窗口下 CPU 占比有限，若后续历史更长可再做增量 turn/索引。
- 宽度或主题切换仍全量重建（语义要求），但不会误触发在普通选择/流式帧。
- 日志文件（`--log-file`）仍按事件同步写入；本次未测到其阻塞，保留原行为。
- 后台无变化重绘过滤只覆盖纯 timeline delta；其余后台 RPC/事件与 120ms 轮询仍保持原有标脏策略。
- 未更换 TUI 框架、未引入渲染线程。

## 回归与测试

- 新增 `src/perf_tests.rs` 可重复 release synthetic 性能测试（10 项，默认 ignored）。
- 新增真实 tokio channel/select 调度回归（`src/main.rs`）：持续服务端通道流下 deadline/tick 期限仍触发；终端输入与服务端通道同时持续就绪时，连续输入步长有界、服务端事件仍被处理且 deadline 到期触发。
- 新增缓存等价回归（`src/ui/cache_tests.rs`）：每次增量更新后渲染的完整 buffer（字符、前景/背景色、修饰符）与清空 `lines_cache` + `projection` 后冷重建的 buffer 逐单元一致，同时逐项比较点击/悬停热区快照（`hit_map`、`timeline_rows`、`timeline_collapsed_rows`、`timeline_rewind_button`、`timeline_fork_button`、`file_links`、`agent_id_button`）并断言夹具确实存在文件链接与时间线行点击区域；覆盖初始渲染、选择移动、展开工具、对话折叠与段展开选择、工具生命周期更新、分页历史插入、宽度切换、主题切换及主题后选择、epoch 替换，以及 1999→2000→2001 条触发 2000 条截断淘汰路径。
- 其余新增测试覆盖：事件批处理时间/条数预算、绘制调度合流与输入优先、后台 timeline 标脏过滤、`append_live` 重复/乱序/工具生命周期/2000 条截断/epoch 替换的 revision 与版本一致性、160 条历史下选择移动不重解析 Markdown、流式 delta 只重解析尾部、重复 delta 不失效缓存。
- 既有测试继续覆盖：分页/epoch、工具更新、折叠与滚动锚点、主题/宽度切换、文件链接命中、fork/rewind 徽标与点击。
- 通过：`cargo test --locked`（649 passed，10 ignored perf tests）、`cargo clippy --locked --all-targets -- -D warnings`；新增文件 `src/perf_tests.rs`、`src/ui/cache_tests.rs` 通过 `rustfmt --edition 2024 --check`。
- 格式说明：新增/修改 hunks 按 rustfmt 1.11 风格对齐（包括 `main.rs` 模块声明顺序）；`cargo fmt --all -- --check` 在当前 `master` 基线即失败（历史文件如 `src/ui/tests.rs` 整文件缩进、多处换行与 rustfmt 1.11 不一致），保留基线历史格式问题，未提交全仓格式化以免混入无关改动。

## 2026-12-26 增量性能审计与修复

- **实时 Agent 统计与生成速度（`a37a5dc`）**：
  - **确认无问题**：`agent.statistics.get.request` 仅在打开 `Modal::ContextUsage` 或弹窗内按 `r` 时按需发起一次，不在 `tick` 热路径轮询；关闭弹窗后零请求、零额外重绘；渲染逻辑按需读取当前弹窗状态。
- **模型目录缓存持久化（`72b6cbb`、`src/model_catalog_cache.rs`、`src/state/rpc.rs`）**：
  - 确认仅在启动 `run_tui` 时读盘一次，渲染热路径零磁盘 I/O。
  - **已修复重复 fsync 落盘**：原 `provider.available.list.request` / `provider.models.list.request` 每次返回均无条件克隆全量缓存、pretty JSON 序列化并 `sync_all()` + `rename()`；现为 `ProviderInfo` 补充 `PartialEq, Eq` 并比对新旧数据，仅实际变化时才调用 `persist_model_catalog_cache()`。
- **交互式队列弹窗（`f73aa09`、`src/state/queued_messages.rs`、`src/ui/modal/queued_messages.rs`）**：
  - **确认无问题**：`queued_messages_view` 仅在弹窗打开渲染或执行队列动作时调用，未开弹窗的主渲染与 `tick` 路径零开销。
