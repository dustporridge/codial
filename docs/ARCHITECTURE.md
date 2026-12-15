# Codial 工程架构

```text
clients/web ── clients/sdk ── HTTP + SSE ─┐
其他客户端 ── HTTP / OpenAPI ─────────────┤
本机 CLI 与 Agent ── MCP stdio ──────────┤
                                       server/server
                                      ↙            ↘
                              application   ←      infra ── SQLite / 文件系统
                              ↓         ↘           ↓
                             engine ────────→     domain
```

## 依赖边界

| 模块 | 职责 | 仓库内依赖 |
| --- | --- | --- |
| [domain](../server/domain/src/lib.rs) | 工程配置、分类、代码单元、链路、复核规则 | 无 |
| [engine](../server/engine/src/scan.rs) | 语法树、结构信号、引用和方法级调用图 | domain |
| [application](../server/application/src/lib.rs) | 工作区用例、扫描编排、复核、模块视图、仓储接口 | domain、engine |
| [infra](../server/infra/src/lib.rs) | 配置和索引文件、SQLite 读写、并发校验 | application、domain |
| [server](../server/server/src/main.rs) | CLI、HTTP、SSE、MCP、OpenAPI 与依赖装配 | application、domain、infra |
| [SDK](../clients/sdk/src/sdk/index.ts) | 浏览器与 Node 通用的 HTTP 客户端 | OpenAPI 类型及客户端 DTO |

同一 Rust 进程内以库调用分析引擎。Web 宿主脚本只负责运行和打包。未来桌面或 IDE 客户端可以复用同平台服务端，或独立根据 OpenAPI 生成客户端。

## 扫描和复核

1. 读取工作区，按工程选择技术栈和规则包。解析缓存按工程、相对路径、源码 BLAKE3、增强开关和规则版本校验。
2. Tree-sitter 提取方法、参数与调用线索。Vue 单文件组件先提取脚本。按工程重建符号索引、入口、关系和方法链路。每次还会读取源文件和重新计算图。
3. 按工程签名跳过未变化分区，在一个 SQLite 事务中提交变更。加载时叠加人工和 Agent 裁决。结构指纹失效时回到静态结果并加入复核队列。复核后按受影响工程重算链路。
4. 从入口链中选择功能层方法作为锚点，形成画布的功能链路和工程模块。模块提案在确认前和生效结果分开。Agent 不能修改人工裁决。
5. 服务端发布新的内存快照并通过 SSE 通知前端。MCP 或 CLI 独立进程修改本地工作区后由服务端检测文件变化。

## 存储与限制

工作区配置位于 `codial/workspace.json`。Rust 原生分析和复核库位于 `codial/analysis.sqlite3`。全局索引默认位于用户目录 `.codial/workspaces.json`，可通过 `CODIAL_HOME` 隔离。旧版数据库不参与加载。

扫描并发上限为 4 个工程，且不超过可用并行度。目前按行持久化，启动会装载工作区快照。工程分页读取和模块聚合仍有显著的内存开销。规则、模块和客户端接口的具体覆盖范围见[验收记录](dev/Rust重构进度.md)。
