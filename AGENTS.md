# ait-tui

- 用户提出的所有关于 ait-tui 的需求都必须按时间追加记录到 `doc/requirements.md`，写清日期、需求、状态与落点。
- 文档索引见 `doc/README.md`。
- Rust 项目用 git worktree 开发时，多个 worktree 共享同一个 cargo target 目录（如通过环境变量 `CARGO_TARGET_DIR` 指向共享目录），避免每个 worktree 各自生成 target 造成 SSD 占用和重复编译。
