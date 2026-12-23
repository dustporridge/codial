# Codial 工程架构

[文档导航](./README.md) · [引擎契约](./classification/引擎分层与扩展契约.md) · [服务端开发](./server/Rust服务端.md)

Codial 的桌面端和 Web 端共用本机 Rust 服务。服务端由八个 crate 组成，构建为一个 `codial` 可执行文件。查找实现和测试时从[服务端模块表](server/README.md#开发定位)进入。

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
Desktop (GPUI) ── HTTP / SSE ──┐
Web (SDK) ─────── HTTP / SSE ──┤
CLI ───────────────────────────┴─ app / workflows
                                   ├─ found       工作区与工程登记
                                   ├─ classifier  快照、复核、工作台 → engine
                                   ├─ spec        Spec 与节点状态文档
                                   ├─ ui          UI 设计、单组件 Vite 沙箱与 Props
                                   └─ agent       安装、会话、ACP → Agent 子进程
Agent 子进程 ── MCP stdio ── codial mcp → app / workflows
```

[Cargo 工作区](../server/Cargo.toml)通过 `shared` 提供公共类型、文件和 SQLite 工具。五个业务模块之间的协作由 `app` 编排。引擎只消费非数据库公共能力。新增依赖或协议入口时运行[边界检查](../tooling/scripts/check-server-boundaries.mjs)。

桌面端和 Web 可以连接同一个服务进程。该进程维护当前工作区和对应事实快照，切换后通知客户端刷新。独立 MCP 进程仍使用启动时指定的根目录。客户端切换工作区前应保存草稿。详见[工作区选择](server/Rust服务端.md#工作区选择)。

## 数据归属

| 范围 | 保存内容 | 维护入口 |
|---|---|---|
| 工作区 `.codial/state.sqlite3` | 工程配置、分析快照、复核、会话、Spec 历史、文档元数据与 UI 设计/组件 Props | [存储与事务](server/README.md#工作区数据) |
| 工作区 `.codial/` 中的 Markdown | 四级节点正文和独立 Spec 的文件镜像 | [正文与版本](spec/Spec驱动开发落地方案.md#3-存储与恢复) |
| 工作区 `codial/docs/`、`codial/skills/` | 标注生成的文档和 Skill | [备份范围](spec/工作区开发记录与跨设备迁移设计.md#备份范围) |
| 用户级目录 | 工作区注册表、Agent 设置和安装、桌面偏好 | [Agent 会话偏好](agent/README.md#桌面会话偏好) |

## 扫描到工作台

1. [扫描用例](../server/app/src/workflows/scan.rs)按工程组织输入。引擎按语言驱动与激活插件解析文件。局部声明、解析问题和跨文件绑定索引分开维护。
2. [分析管道](../server/modules/classifier/engine/src/pipeline/mod.rs)构建调用图并标注调用点。分类规则只读已提取的事实，统一仲裁主职责。资源访问可与主职责并存。
3. [复核](../server/modules/classifier/src/review)将人工和 Agent 决策叠加到静态结果。指纹不再匹配时需要重新确认。方法职责变化会影响功能投影，不能成为新增调用边的依据。
4. [业务用例](../server/modules/classifier/src/workbench)在工程内维护模块。工作区按 HTTP 方法、路径、服务等证据匹配跨工程端点。[工作台](../server/modules/classifier/src/workbench/projection.rs)将契约投影到模块，并在业务域范围内筛选。
5. 桌面可通过 `GET /api/facts?workbench=1` 同时获取事实和工作台。`GET /api/domains` 返回模块索引和契约。业务域管理使用 `/api/business-domains/{action}`。

## 写入边界

- 扫描可以在本地独立完成。持久化的单文件事实先于工程级绑定，复核后的有效视图不能回填为解析缓存。[增量索引与回归](./classification/模块边界与回归验收.md)说明版本失效条件。
- [Agent](./agent/README.md)通过 ACP 接入，Codial 工具通过 MCP 暴露。工具范围、可写权限和目标版本分开校验。平台同步命令可以应用规划，Spec 创建只新增草稿。
- [知识和 Spec](./spec/Spec驱动开发落地方案.md)由应用层和存储层管理。验收后更新节点正文需要单独复核。分析引擎不依赖文档内容或在线模型。
- 变更接口后应更新 Rust 路由、OpenAPI 描述、SDK 类型和联调用例。执行步骤见[构建与发布](./publishing.md)。
