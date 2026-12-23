# Rust 服务端

[文档总览](../README.md) · [工程分层](../ARCHITECTURE.md) · [构建与分发](../publishing.md) · [实现与验收](../classification/源码事实与分析验收.md)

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

表中以 Windows 为例。Cargo 默认运行 `codial-app` 包的 `codial` 程序。`--` 左边是 Cargo 参数，右边交给 Codial。例如 `cargo run --release -- serve --port 3781` 启动优化构建并监听 3781。

### 用单独工作区练习 CLI

```powershell
cargo run -- init --root ../.codial-home/demo
cargo run -- project add ../clients/web --root ../.codial-home/demo
cargo run -- scan --root ../.codial-home/demo
cargo run -- status --root ../.codial-home/demo
cargo run -- serve --root ../.codial-home/demo
```

首次创建工作区时执行 `init`，每个工程只需登记一次。Web 端首次使用时先在 `clients` 执行 `npm ci`。另开终端进入 `clients/web` 运行 `npm run dev:ui`，访问 [Web 工作台](http://127.0.0.1:5199)。变更 Rust 源码后停止旧进程再重新运行。仅运行 Rust 时默认提供 HTTP 接口，`--static ../clients/web/dist/web` 可托管已构建界面。`serve --read-only` 禁止 HTTP 写入。

已有本机编译产物时，`npm run dev` 可以同时启动服务端和 Vite。此命令优先使用协议匹配的 Debug，否则尝试 Release。设置 `CODIAL_SERVER_PROFILE` 后只检查指定模式。已经用 Cargo 启动服务端时，配合 `npm run dev:ui` 可以避免端口冲突。

## 工作区选择

服务端依次检查 `--root`、`CODIAL_WORKSPACE`、当前目录的 `.codial/state.sqlite3` 和最近打开的工作区。可写服务在首次启动且无上述配置时等待用户选择根目录。已运行的 MCP 进程继续使用启动时的工作区。

`init` 使用 `--root` 或当前目录。执行 `project add`、`project remove` 或 `scan` 时，需要明确指定工作区、设置 `CODIAL_WORKSPACE` 或在工作区根目录执行，以免修改其他工程。开发脚本默认传入仓库内的开发工作区。

### 打开已有目录

工作区列表来自用户注册表 `workspaces.json`，默认位于用户主目录的 `.codial/`，服务端可用 `CODIAL_HOME` 指定其他目录。注册表只记录位置、名称与最近选择。当前工作区以 `GET /api/workspace` 的返回值为准。

- 列表切换只打开已有配置。若目录已移动或配置缺失，桌面端提示重新选择，服务端不会在原路径补建空工作区。
- 手动打开时，`initialize: true` 允许新建。已存在 `.codial/state.sqlite3` 时读取其中的名称与工程清单，忽略表单里的新名称。
- 没有状态库但有 `codial/workspace.json` 时，HTTP 打开流程可以导入通过校验的 v1 配置，保留原文件和原工程路径。旧分析库、Spec 历史和对话不会随配置自动迁入。先核对工程路径再重扫。CLI 的 `init` 仅用于新建。
- 切换失败时当前工作区保持不变。先检查接口返回的错误、目录权限、配置版本和管理目录中的冲突文件，保留原始数据。

实现见[注册与切换](../../server/app/src/workflows/registry.rs)、[配置校验](../../server/modules/found/src/registration.rs)和[工作区回归](../../server/app/src/http/spec_tests.rs)。

## 项目工作台接口

桌面端从 [工作区接口](../../server/app/src/http/workspace.rs) 选择根目录。项目工作台根据[工作区工程配置](../../server/modules/classifier/src/workbench/projection.rs)直接生成。

| 请求 | 用法 |
| --- | --- |
| `POST /api/workspace` | 传绝对路径 `root`。传 `initialize: true` 时可在指定目录直接初始化，`name` 仅新建时可选。已有配置直接打开 |
| `POST /api/projects` | 导入时传 `root`、`path` 和 `scan: true`。新建时传 `root`、`create: true`，`path` 必须为一个未占用的子目录名 |
| `GET /api/workbench` | 返回全部工程、模块、内部连线、业务域和草案 |
| `GET /api/workbench?businessDomainId=…` | 查看域内成员、功能、连线及失效引用 |
| `GET /api/sync-state` | 查询当前工作区的分层增量状态 |
| `POST /api/business-domains/{action}` | `save`、`delete` 使用工作台的 `revision`，`approve`、`discard` 使用 `proposalId`。详见[业务域操作](../classification/功能链路与业务模块.md) |

切换工作区后重新获取 `root` 和 `revision`。移除工程时清理引用，保留工程源码。

## 分析结果与复核

工程内主链使用入口、核心、出口。协议保留 `entry`、`function`、`foundation`，另有 `support` 和 `data`。`unclassified` 表示证据不足或最高票冲突。依据见[引擎分层与扩展契约](../classification/引擎分层与扩展契约.md)。

| 请求 | 返回内容与边界 |
|---|---|
| `GET /api/facts?workbench=1` | 工作区事实、工作台、最近变更影响与工程版本 |
| `GET /api/functional-chains?projectId=…` | 单工程功能链路 |
| `GET /api/domains` | 模块索引与跨工程契约。业务域详情另用工作台的 `businessDomainId` 参数 |
| `GET /api/exit-points`、`GET /api/contract-matches` | 出口事实与契约匹配，分别检查目标匹配、功能追溯 |
| `GET /api/classify/queue` | 分页对象。通过 `items` 读本页，默认 20 条、最多 50 条 |
| `GET /api/classify/explain?unitId=…` | 当前指纹、静态依据、单元及方法决策 |
| `GET /api/sync-state`、`GET /api/layer-status` | 分层待处理项与状态，和是否需要重新解析源码分别判断 |

## 接口与 Agent

- `cargo run -- openapi` 输出 HTTP 描述。`GET /api/health` 返回 API 版本、运行时和只读状态。SDK 的分页接口与数组接口见[复核队列](../classification/引擎分层与扩展契约.md#复核队列与客户端)。
- `cargo run -- mcp --root <目录> --profile classify --read-only` 启动只读 stdio 工具服务。可写会话的分类提交必须携带当前 `fingerprint`、`reason` 和非空 `evidence` 数组。详见[分类修正](../agent/Agent分类修正.md)。
- 扫描返回 `scanStats.parsed` 和 `scanStats.reused`。按工程或栈扫描可传 `projects` 或 `stacks` 字符串数组。`profiles.genericOnly` 关闭框架增强。
- `POST /api/projects` 默认只登记。Web 和 `api.addProject({ path, scan: true })` 会登记并扫描新增工程。首次扫描失败时，若配置未经其他进程修改，服务端撤销本次登记。SDK 默认扫描超时为 180 秒，其他普通请求为 30 秒。
- 手动切换、增删工程和扫描共用进程内写锁。复核表使用版本号校验并发写入。独立 CLI 和 MCP 进程写入后，HTTP 服务会检测配置文件和数据库变动。

- 可写服务在启动或切换工作区时检查缓存版本，需要时安排升级重扫。源码变更检测约每 1.5 秒轮询一次，防抖后按受影响工程重扫。文档变化通知与源码重扫分别处理。最近一次影响摘要可通过 `codial_change_summary` 查询。
- 移除工程前核对工程 ID 和下游业务域。移除登记会清理相关分析记录和归属，工程源码保留。重扫可恢复源码事实，人工裁决请通过[工作区备份](../spec/工作区开发记录与跨设备迁移设计.md)保护。
- 独立 Spec 使用 `/api/specs`，会话绑定及文档提案使用 `/api/specs/link`，常驻状态文档使用 `/api/knowledge`。见[文档接口](../spec/Spec驱动开发落地方案.md)。

## 数据库和本地文档

SQLite 文件通过只读连接提取元数据。外部数据库通过 `tbls` 提取元数据，服务进程从 PATH 或 `CODIAL_TBLS` 环境变量定位程序。连接串可通过 `CODIAL_DSN_` 前缀的环境变量引用，传给子进程时使用 `TBLS_DSN`。Windows 下含密码、连接串或自定义连接参数的配置使用当前用户的 DPAPI 保护，连接查询不返回这些字段。其他平台通过环境变量提供敏感连接串。

标注生成的文档和 Skill 写到工作区的 `codial/docs` 和 `codial/skills`，重名时生成带序号的文件。撤销标注只改变关联记录，保留已生成的文档。

## 开发入口

- [领域模型](../../server/modules/classifier/engine/src/model) 与[复核规则](../../server/modules/classifier/src/review/model.rs)
- [扫描](../../server/modules/classifier/engine/src/pipeline/scan.rs)、[语言解析](../../server/modules/classifier/engine/src/shared/syntax.rs) 和[调用图](../../server/modules/classifier/engine/src/graph/mod.rs)
- [工作区用例](../../server/app/src/workflows/workspace.rs)、[复核](../../server/modules/classifier/src/review/mod.rs)、[增量同步状态](../../server/app/src/workflows/sync_state.rs)、[结构摘要与摘录](../../server/modules/classifier/src/digest.rs)、[模块聚合](../../server/modules/classifier/src/views.rs)、[工作台投影](../../server/modules/classifier/src/workbench/projection.rs) 和[业务域](../../server/modules/classifier/src/workbench/domains.rs)
- [SQLite](../../server/modules/classifier/src/snapshot_store.rs)、[原生 HTTP](../../server/app/src/http/mod.rs)、[增量监听](../../server/app/src/http/incremental.rs)、[Spec 与知识接口](../../server/app/src/http/spec.rs)、[Spec 数据模型](../../server/modules/spec/src/explorer/model/mod.rs) 和 [MCP](../../server/app/src/mcp.rs)
- [Web SDK 联调](../../tests/native/server.test.mjs) 和 [npm 离线安装](../../tests/pack/smoke.mjs)
