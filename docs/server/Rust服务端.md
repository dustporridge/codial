# Rust 服务端

[文档总览](../README.md) · [工程分层](../ARCHITECTURE.md) · [构建与分发](../publishing.md) · [实现与验收](../analysis/源码事实与分析验收.md)

## 从源码运行

Rust 服务端使用独立的 Cargo workspace。以下命令均在 `server` 目录执行。

| 命令 | 对应操作 |
| --- | --- |
| `cargo check --workspace` | 快速检查所有 crate，无需链接完整程序 |
| `cargo test --workspace` | 执行整个服务端的测试 |
| `cargo test -p codial-engine --test declarations` | 验证多声明归属、同名调用、代理配置与缓存一致性 |
| `cargo test -p codial-engine --test resolution` | 验证 Spring、Vue 和 Python 的调用解析 |
| `cargo test -p codial-engine --test frontend` | 验证组件职责、调用点、跨页复用和缓存撤回 |
| `cargo build` | 生成 `target/debug/codial.exe`，不启动 |
| `cargo run -- --help` | 查看 Codial 命令行帮助 |
| `cargo run -- serve` | 编译并启动本地 HTTP 接口，默认端口 3780 |
| `cargo build --release --locked` | 依据 `Cargo.lock` 生成 `target/release/codial.exe` |

表中以 Windows 为例。Cargo 默认运行 `codial-server` 包的 `codial` 程序。`--` 左边是 Cargo 参数，右边交给 Codial。例如 `cargo run --release -- serve --port 3781` 启动优化构建并监听 3781。

### 用单独工作区练习 CLI

```powershell
cd server
cargo run -- init --root ../.codial-home/demo
cargo run -- project add ../clients/web --root ../.codial-home/demo
cargo run -- scan --root ../.codial-home/demo
cargo run -- status --root ../.codial-home/demo
cargo run -- serve --root ../.codial-home/demo
```

首次创建工作区时执行 `init`，每个工程只需登记一次。另开终端进入 `clients/web` 运行 `npm run dev:ui`，访问 [Web 工作台](http://127.0.0.1:5199)。变更 Rust 源码后停止旧进程再重新运行。仅运行 Rust 时默认提供 HTTP 接口，`--static ../clients/web/dist/web` 可托管已构建界面。`serve --read-only` 禁止 HTTP 写入。

已有本机编译产物时，`npm run dev` 可以同时启动服务端和 Vite。此命令优先使用协议匹配的 Debug，否则尝试 Release。设置 `CODIAL_SERVER_PROFILE` 后只检查指定模式。已经用 Cargo 启动服务端时，配合 `npm run dev:ui` 可以避免端口冲突。

## 工作区选择

已安装的 Web 启动器、MCP、`status` 和 `project list` 启动时依次查找 `--root`、`CODIAL_WORKSPACE`、当前目录的 `codial/workspace.json`、最近选中的工作区和默认工作区。仅可写的 `serve` 会在首次启动时初始化默认工作区 `$CODIAL_HOME/default`，未设置 `CODIAL_HOME` 时使用 `~/.codial`。已在运行的 MCP 进程继续使用启动时的工作区。

`init` 使用 `--root` 或当前目录。执行 `project add`、`project remove` 或 `scan` 时，需要明确指定工作区、设置 `CODIAL_WORKSPACE` 或在工作区根目录执行，以免修改其他工程。开发脚本默认传入仓库内的开发工作区。

## 分析结果的职责术语

[整体重构方案](../ARCHITECTURE.md)将工程内主链定义为入口层、核心层和出口层。当前接口沿用 `entry`、`function`、`foundation`，支撑层与数据体使用 `support`、`data`。跨工程契约摘要与业务域过滤统一通过 `GET /api/workbench`（及 `?businessDomainId=...`）返回，旧 `/api/domains*` 已下线；后续按统一出口 ID 定位的细粒度查询仍在设计中。

## 接口与 Agent

- `codial openapi` 导出当前协议，无需打开工作区。`GET /api/health` 返回 API 版本、运行时和只读状态。
- `codial mcp --root <目录>` 启用 stdio 工具服务。`mcp --read-only` 在工具列表和执行入口都禁用写操作。
- Agent 通过 `codial_classify_queue` 和 `codial_classify_explain` 获取证据，再用 `codial_classify_units` 提交。可以传入结构指纹，防止依据改变后写入过时结论。服务端将 MCP 提交记为 Agent。人工分类优先。
- 扫描返回 `scanStats.parsed` 和 `scanStats.reused`。按工程或栈扫描可传 `projects` 或 `stacks` 字符串数组。`profiles.genericOnly` 关闭框架增强。
- `POST /api/projects` 默认只登记。Web 和 `api.addProject({ path, scan: true })` 会登记并扫描新增工程。首次扫描失败时，若配置未经其他进程修改，服务端撤销本次登记。SDK 默认扫描超时为 180 秒，其他普通请求为 30 秒。
- 手动切换、增删工程和扫描共用进程内写锁。复核表使用版本号校验并发写入。独立 CLI 和 MCP 进程写入后，HTTP 服务会检测配置文件和数据库变动。
- **跨工程工作台与业务域**：`GET /api/workbench`（支持 `?businessDomainId=...`）、`GET /api/layer-status`、`GET /api/sync-state` 与 `GET /api/facts?workbench=1` 输出跨工程模块、`call`/`http` 契约投影与分层增量同步状态；`POST /api/business-domains/{save,delete,approve,discard}` 管理 `codial/workspace.json` 中的 `businessDomains` 与 `businessDomainDraft`。MCP 按 `--profile <plan|project|classify|module|domain|dev|all>` 裁剪工具面，提供 `codial_layer_status`、`codial_sync_state`、`codial_unit_digest`、`codial_source_excerpt`、`codial_layer_feedback`、`codial_business_domain*`（含 `filter: all|unassigned|dirty` 与局部补丁 `codial_business_domain_plan_patch`）、`codial_module_plan_*`（提案工具支持 `apply: true` 一步校验并应用，详见[分层归纳规范](../analysis/分层归纳规范.md)与[功能链路与业务模块](../analysis/功能链路与业务模块.md)）。
- **工程删除级联清理与自愈 GC**：移除工程时确定性级联清理 L0 SQLite 缓存（`AnalysisStore::purge_project`）、L1 `reviews`、L3 `modules` / `moduleDrafts` 与 L5 `businessDomains` / `businessDomainDraft`（失去所有 `core` 成员的业务域自动删除，仍有其他工程 `core` 成员的域剔除失效引用并标记 `dirty: true`）；可写服务启动或切换工作区时自动执行 `Workspace::heal_orphans()` 清理历史遗留孤儿引用。
- **解析器版本自动检测与 L3 自动继承**：`codial_engine::scan::PARSER_VERSION` 标识当前解析器版本；启动或切换工作区时若检测到缓存 `sourceHash` 落后于当前版本，后台自动触发升级重扫并推送 SSE 刷新。L3 模块投影中，同一锚点类若已确认链路全部归属唯一确认模块，该类新增方法产生的新链路自动继承归属（`inherited: true`），无需调用 Agent。
- **结构化档案与 Spec/Dev 追踪**：`GET/POST /api/spec` 与 `POST /api/spec/finish` 读写工作区 `.codial/` 下的模块或业务域档案（共用 `project`、`spec`、`dev`，模块模式另含 `engineering`、`module`，业务域模式另含 `domain`）。[四种归属与独立 Spec](./Spec驱动开发落地方案.md) 使用单独的 GET/POST /api/specs。旧版接口具备符号链接/重解析点安全校验、512 KiB 上限、`.spec.lock` 文件锁与 `revision` 乐观并发检查；验收归档将 `spec.md` 与 `dev.md` 快照写入 `archive/<timestamp>/` 并重置为 `idle`。MCP 提供 `codial_spec_read`、`codial_spec_check`、`codial_spec_write`。
- **增量监听与变更影响摘要**：可写服务启动后，后台 `incremental::watch` 每 1.5 秒检查 `.codial/` 文档与各工程源码摘要，防抖后仅重扫变更工程，计算 `units / features / modules / edges / affectedModules / affectedDomains / affectedChains` 差异写入 `codial/last-impact.json` 并通过 SSE 推送变更；MCP 提供 `codial_change_summary` 读取最近一次影响摘要。

## 数据库和本地文档

SQLite 文件通过只读连接提取元数据。外部数据库通过 `tbls` 提取元数据，服务进程从 PATH 或 `CODIAL_TBLS` 环境变量定位程序。连接串可通过 `CODIAL_DSN_` 前缀的环境变量引用，传给子进程时使用 `TBLS_DSN`。Windows 下含密码、连接串或自定义连接参数的配置使用当前用户的 DPAPI 保护，连接查询不返回这些字段。其他平台通过环境变量提供敏感连接串。

知识文档和 Skill 写到工作区的 `codial/docs` 和 `codial/skills`，重名时生成带序号的文件。撤销标注只改变关联记录，保留已生成的文档。

## 开发入口

- [领域模型](../../server/domain/src/analysis.rs) 与[复核规则](../../server/domain/src/review.rs)
- [扫描](../../server/engine/src/scan.rs)、[语言解析](../../server/engine/src/syntax/mod.rs) 和[调用图](../../server/engine/src/graph.rs)
- [工作区用例](../../server/application/src/workspace.rs)、[复核](../../server/application/src/review/mod.rs)、[增量同步状态](../../server/application/src/sync_state.rs)、[结构摘要与摘录](../../server/application/src/analysis/digest.rs)、[模块聚合](../../server/application/src/analysis/views.rs)、[工作台投影](../../server/application/src/portfolio/workbench.rs) 和[业务域](../../server/application/src/business/business_domains.rs)
- [SQLite](../../server/infra/src/snapshot.rs)、[原生 HTTP](../../server/server/src/http/mod.rs)、[增量监听](../../server/server/src/http/incremental.rs)、[规范文档](../../server/server/src/spec.rs) 和 [MCP](../../server/server/src/mcp.rs)
- [Web SDK 联调](../../tests/native/server.test.mjs) 和 [npm 离线安装](../../tests/pack/smoke.mjs)
