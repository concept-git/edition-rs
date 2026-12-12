# CLAUDE.md

Rust 分层架构后端服务（Cargo workspace），按限界上下文与三层依赖边界组织。

## Project map

- `crates/server/` - 组合根入口（路由、装配、启动）
- `crates/platform/db/` - 数据库连接、租户 RLS、幂等
- `crates/platform/outbox/` - 事务性发件箱
- `crates/platform/log/` - 日志与可观测性
- `crates/{identity,access,audit,authoring,release,delivery}/domain/` - 纯领域模型与不变量（不依赖外层）
- `crates/{identity,access,audit,authoring,release,delivery}/app/` - 用例、端口与跨模块契约（不依赖 `io` / `server`）
- `crates/{identity,access,audit,authoring,release,delivery}/io/` - HTTP、Postgres、外部网关适配

<important if="you need to run commands to build, test, or check architecture">

| Command | What it does |
|---|---|
| `python3 scripts/check-architecture.py` | 校验 crate 分层与依赖边界 |
| `cargo test --workspace --lib` | 运行全量单元测试 |
| `cargo test --workspace --no-run` | 验证全量测试（含集成测试）编译 |

</important>

<important if="you are designing data structures, domain models, or parsing external input">

- 先定数据结构，再写业务逻辑；把业务不变量编码进类型系统，让非法状态无法被构造或写出。
- 外部数据在边界处只解析一次（`parse` / `TryFrom`），进入内部后直接信任类型，不再重复校验。
- 禁止用沉默编译器警告或运行时兜底掩盖设计缺陷。

</important>

<important if="you are writing private helper functions or refactoring validation or conversion logic">

- 避免不必要的私有方法：私有校验/转换辅助函数往往是缺少类型建模的信号。
- 优先通过新类型（Newtype）、状态枚举（State Enum）和 `From` / `TryFrom` 表达规则，而不是堆叠裸原始类型的私有辅助函数（参考 `crates/release/domain/src/drift.rs`、`crates/delivery/domain/src/lib.rs`）。
- 只有当代码已经清晰、局部且确实不对应独立领域概念时，才保留简短的私有辅助函数。

</important>

<important if="you are writing comments or documenting domain logic">

- 对领域概念、状态机流转、关键不变量和“为什么这样做”补充简洁的中文注释。
- 不写复述代码字面意思的废话注释。

</important>

<important if="you are planning changes, refactoring, or writing tests">

- 遵循 ub-mode：先跑通（First Make it Work）-> 再做好（Then Make it Right）-> 守习惯（Follow Practice）。
- 一项决策只存在于一个地方；先做减法，再做加法。
- 写行为测试而非实现测试；每次改动按可验证的小单元推进。

</important>
