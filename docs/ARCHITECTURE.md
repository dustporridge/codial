# Codial 工程架构

[文档导航](./README.md) · [引擎契约](./classification/引擎分层与扩展契约.md) · [服务端开发](./server/Rust服务端.md)

本文描述当前实现（11 crate 模块化单体架构）。详细边界与验收清单见[服务端模块化重构方案（已实施）](./server/服务端模块化重构方案.md)。

## 工作区与项目工作台

一个工作区绑定一个本地根目录。工作台自动聚合该工作区的全部工程，用户无需再创建工作台或向它分配工程。工程可以登记现有路径，也可以在根目录下创建。项目工作台与工程是资源管理器中的同级入口。

| 对象 | 身份与归属 | 用途 |
|---|---|---|
| 工作区 | 本地根目录 | 配置、索引、复核和文档的隔离范围 |
| 项目工作台 | 当前工作区唯一，文档范围为 `workspace` | 全项目状态、工程之间的关系、跨工程业务域 |
| 工程 | `projectId` | 单工程扫描、五类职责、功能链路和业务模块 |
| 业务模块 | 工程与模块的组合标识 | 跟踪同一工程内相关的功能 |
| 业务域 | `domainId`，成员指向具体工程模块 | 描述多个模块如何协作，允许跨工程 |
| Spec | 工作区内独立 ID | 记录一次变更，可关联上述四类文档节点 |

类和方法是源码定位对象，没有独立的常驻状态文档。节点的当前约束和一次需求的变更记录分别维护，见[四级关联设计](./spec/驱动开发与四级关联设计.md)。

## 运行与依赖

```text
桌面 GPUI / Web SDK ── HTTP + SSE ── codial-server (唯一二进制 codial)
                                       ├── workflows ── 6 个业务模块 (workspace / analysis / workbench / agent / spec / knowledge)
                                       ├── analysis ── engine ── foundation
                                       ├── workbench ── analysis ── foundation
                                       └── adapters/acp ── agent ── foundation
本地 Agent ── MCP stdio ── codial mcp ── workflows / 业务模块
```

[Cargo 工作区](../server/Cargo.toml)包含 11 个 crate，依赖关系由 [check-server-boundaries.mjs](../tooling/scripts/check-server-boundaries.mjs) 在 `--strict` 模式下强制校验。分析引擎在 Rust 服务端进程内运行。桌面与 Web 可以连接同一个本地 HTTP 服务。MCP 是独立的 stdio 进程，读取启动时绑定的工作区。

| 模块 | 责任 |
|---|---|
| [foundation](../server/foundation/src) | 强类型标识、四级 `NodeRef`/`Scope`、`Revision`、统一错误、原子写文件与可选 SQLite 事务 |
| [engine](../server/engine/src) | 技术栈探测、语法提取、绑定、关系图、静态职责与功能链路（不依赖 SQLite 或上层模块） |
| [modules/workspace](../server/modules/workspace/src) | 工作区生命周期、工程登记、目录边界、用户级注册表 |
| [modules/analysis](../server/modules/analysis/src) | L0–L2 扫描持久化、增量索引、复核叠加、方法职责与有效视图 |
| [modules/workbench](../server/modules/workbench/src) | L3 业务模块、L4 跨工程契约、L5 业务域、画布投影与导航 |
| [modules/agent](../server/modules/agent/src) | 托管 Agent 安装与发现、登录诊断、会话历史、能力目录与 `AgentRuntime` 抽象 |
| [modules/spec](../server/modules/spec/src) | 工作区独立 Spec 文档、节点关联、阶段机、任务校验、证据与 Markdown 镜像 |
| [modules/knowledge](../server/modules/knowledge/src) | 四级节点常驻状态文档、版本历史、提案复核与 Markdown 镜像 |
| [adapters/acp](../server/adapters/acp/src) | ACP 协议实现、本地子进程管理、流式事件转换与工具审批 |
| [workflows](../server/workflows/src) | 跨模块编排（导入、移除、增量同步、规划、Spec 与知识联动） |
| [server](../server/server/src) | 唯一二进制 `codial`：CLI、HTTP/SSE、MCP stdio 与装配 |
| [desktop](../clients/desktop/src) · [web](../clients/web/src) · [sdk](../clients/sdk/src) | 本地交互、渲染与协议访问。客户端不直接修改分析库 |

## 扫描到工作台

1. [扫描用例](../server/application/src/analysis/scan.rs)按工程组织输入。引擎按语言驱动与激活插件解析文件。局部声明、解析问题和跨文件绑定索引分开维护。
2. [分析管道](../server/engine/src/pipeline/mod.rs)构建调用图并标注调用点。分类规则只读已提取的事实，统一仲裁主职责。资源访问可与主职责并存。
3. [复核](../server/application/src/review)将人工和 Agent 决策叠加到静态结果。指纹不再匹配时需要重新确认。方法职责变化会影响功能投影，不能成为新增调用边的依据。
4. [业务用例](../server/application/src/business)在工程内维护模块。工作区按 HTTP 方法、路径、服务等证据匹配跨工程端点。[工作台](../server/application/src/portfolio/workbench.rs)将契约投影到模块，并在业务域范围内筛选。
5. 桌面可通过 `GET /api/facts?workbench=1` 同时获取事实和工作台。`GET /api/domains` 返回模块索引和契约。业务域管理使用 `/api/business-domains/{action}`。

## 写入边界

- 扫描可以在本地独立完成。持久化的单文件事实先于工程级绑定，复核后的有效视图不能回填为解析缓存。[增量索引与回归](./classification/模块边界与回归验收.md)说明版本失效条件。
- [Agent](./agent/README.md)通过 ACP 接入，Codial 工具通过 MCP 暴露。工具范围、可写权限和目标版本分开校验。平台同步命令可以应用规划，Spec 创建只新增草稿。
- [知识和 Spec](./spec/Spec驱动开发落地方案.md)由应用层和存储层管理。验收后更新节点正文需要单独复核。分析引擎不依赖文档内容或在线模型。
- 变更接口后应更新 Rust 路由、OpenAPI 描述、SDK 类型和联调用例。执行步骤见[构建与发布](./publishing.md)。
