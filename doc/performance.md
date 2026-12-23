# 资源占用对比：ait-tui vs ait 桌面版

> 结论：内存上 ait-tui 约为 ait 桌面版整体的 1/20（PSS 22.8 MB vs 约 516 MB）；CPU 空闲时同量级（单核百分比约 10%–13%）。数据为单次采样，且 ait-tui 为 debug 构建，仅作量级参考。

## 采样环境

- 时间：2026-12-23，12 核 Linux 桌面，15 GiB 内存，采样时 load average 约 2.2。
- ait-tui：`target/debug/ait-tui`（debug 构建），运行约 42 分钟，14 线程。
- ait 桌面版：Electron 外壳 + 内嵌 `aitd` 后台进程（含 renderer、GPU、network utility、zygote、terminal-host），运行约 22 小时。
- 口径：`%CPU` 以单核为 100%；内存取 `/proc/<pid>/smaps_rollup` 的 RSS / PSS / Swap（kB 换算为 MB，保留一位小数）；CPU 取 10 秒 `/proc/<pid>/stat` 差分采样，另附一次 `top` 瞬时值。

## 汇总

| 对象 | RSS | PSS | Swap | CPU（10 秒采样） | CPU 生命周期均值 |
|---|---|---|---|---|---|
| ait-tui（debug） | 26.0 MB | **22.8 MB** | 17.8 MB | **12.7%** | 10.0% |
| ait 桌面版整体 | 590.3 MB | **516.4 MB** | 约 345.5 MB* | **11.6%** | 约 6% |
| 其中：Electron renderer | 309.3 MB | 292.1 MB | 253.3 MB | 0.5% | 约 0.9% |
| 其中：`aitd` daemon | 181.9 MB | 178.3 MB | 92.2 MB | 10.0% | 4.6% |
| 其中：Electron 主进程 | 46.9 MB | 28.8 MB | — | 1.0% | 约 0.5% |
| 其中：Electron GPU 进程 | 26.6 MB | 14.1 MB | — | 0.1% | — |
| 其中：network utility | 8.5 MB | 1.6 MB | — | 0.0% | — |
| 其中：zygote ×3 | 13.7 MB | 1.1 MB | — | 0.0% | — |
| 其中：`aitd` terminal-host | 3.4 MB | 0.4 MB | — | 0.0% | — |

\* Swap 已测到的两项（renderer + `aitd`）合计，主进程未计入。

## 结论

- **内存**：ait-tui 约 22.8 MB PSS，是 ait 桌面版整体（约 516 MB）的约 1/20；即使只和纯 `aitd` daemon（约 178 MB PSS）比，也小约 8 倍。桌面版主要消耗在 Electron renderer（约 292 MB PSS）和 `aitd`（约 178 MB PSS），且两者合计已换出约 346 MB。
- **CPU**：空闲时两者同一量级，均在单核的 10%–13%；`ait` 侧主要来自 `aitd` 后台（10 秒采样 10.0%），ait-tui 随界面刷新与交互波动（`top` 瞬时 15.0%）。
- **注意**：ait-tui 当前是 debug 构建（未开优化），release 构建的内存和 CPU 预期更低；采样期间机器本身有后台构建负载（load 约 2.2），CPU 数值存在波动，仅作量级参考。
