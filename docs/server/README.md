# 服务端 · 入口与模块边界

[总览](../README.md) · [构建与发布](构建与发布.md) · [工作区命令](../found/README.md)

[Cargo 工作区](../../server/Cargo.toml)包含 `codial-app`、`codial-shared` 和五个业务 crate。`app` 负责启动、协议适配和跨模块协调。业务模块仅依赖内部公共库 `shared`，彼此通过应用层协作。

| 入口 | 职责 |
|---|---|
| [app](../../server/app/src) | 本地服务、CLI、[HTTP](../../server/app/src/http)、[MCP](../../server/app/src/mcp.rs) 与 [workflows](../../server/app/src/workflows) |
| [shared](../../server/shared/src) | 公共标识、错误、文件和 SQLite 工具 |
| [found](../found/README.md) | 工作区与工程登记 |
| [classifier](../classifier/README.md) | 语言、静态分析、复核、业务规划与持久化 |
| [agent](../agent/README.md) | 托管安装、鉴权、会话和 ACP 运行时 |
| [spec](../spec/README.md) | 需求变更、任务验收、节点文档 |
| [ui](../ui/README.md) | 设计修订、组件预览、Props 与批注 |

## 调试一次请求

以工程扫描为例，先确认当前工作区和 [POST /api/scan](../../server/app/src/http/projects.rs) 的工程范围，再看 [扫描工作流](../../server/app/src/workflows/scan.rs) 如何读配置、调用 [Classifier 扫描服务](../../server/modules/classifier/src/service/scans.rs) 并保存快照。查询结果时再检查[分析读取接口](../../server/app/src/http/analysis.rs)。若 HTTP 和 MCP 表现不一致，先比较两边传给用例的参数、权限和工作区。

新增接口时同步核对 [OpenAPI 契约](../../server/app/src/contract.rs)、MCP [工具定义](../../server/app/src/mcp/schema.rs) 和实际分发。只有需要暴露给 Agent 的能力才加入相应 Profile。

## 验证

在 `server` 下执行 `cargo check --workspace --locked`、`cargo test --workspace --locked`。真实工程和本地浏览器的附加条件分别见[分类验收](../classifier/分析验收.md)和 [UI 预览](../ui/预览与版本.md)。在仓库根目录执行 `node tooling/scripts/check-server-boundaries.mjs --strict` 检查内部依赖和单一程序入口。
