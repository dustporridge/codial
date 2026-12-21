# Codial 文档导航与工程现状

Codial 在本机分析多个工程，使用源码事实构建功能链路、业务模块与跨工程关系。无需接入 Agent 即可扫描、浏览和手工维护 Spec。Agent 可参与分类复核、规划与文档提案。

桌面端首次使用时，在左上角选择「新建或打开工作区」，指定本地根目录。每个工作区自带一个项目工作台。点工作区名称旁的「＋」导入已有工程或在根目录新建空工程，所有工程都直接列在工作台下方。点击「详情」查看相应画布与状态文档。

## 1. 按任务查阅

| 想做什么 | 建议阅读顺序 |
|---|---|
| 本地运行、调试或发布 | [Rust 服务端](./server/Rust服务端.md) → [桌面客户端](./client/桌面客户端规范.md) → [构建与发布](./publishing.md) |
| 组织多个项目、共享工程、排查画布缺少连线 | [工作区与项目工作台](./ARCHITECTURE.md#工作区与项目工作台) → [画布范围](./client/画布设计规范.md#6-跨工程工作台与业务域画布约定) → [接口与版本](./server/Rust服务端.md#项目工作台接口) |
| 新建需求、关联多个节点、核对验收 | [四级关联设计](./spec/驱动开发与四级关联设计.md) → [桌面操作](./spec/Spec关联协作.md) → [接口、存储与兼容](./spec/Spec驱动开发落地方案.md) |
| 启用 Agent、检查权限和会话 | [ACP 接入](./agent/README.md) → [协议与接口](./agent/协议与接口设计.md) |
| 改进静态分析或定位错误关系 | [源码事实](./classification/源码事实与分析验收.md) → [分层归纳](./classification/分层归纳规范.md) → [回归验收](./classification/模块边界与回归验收.md) |
| 备份工作区或恢复开发记录 | [备份范围和恢复检查](./spec/工作区开发记录与跨设备迁移设计.md) |

## 2. 工程组成

```text
clients/desktop  Rust + GPUI 桌面端（主力客户端） ─┐
clients/web      Vue Web 端（维护中，部分接口待同步）├─ HTTP + SSE ─┐
ACP Agent  ── codial mcp --profile <…>（stdio） ───┘              │
                                                                   ▼
server/  server（CLI/HTTP/SSE/MCP/ACP）→ application → engine → domain
                                       └→ infra（SQLite / 文件 / 凭据 / Agent 安装）
```

| 位置 | 现状 |
| --- | --- |
| [server/](../server) | Cargo workspace，5 个 crate。Tree-sitter 解析 Java / TS / TSX / Vue / Python，Spring、MyBatis、Feign、Vue 路由、React 路由增强；L0 输出方法摘要（`doc/span/size/throws/literals/calls[].resolution`）与 `parseIssues` |
| [clients/desktop/](../clients/desktop) | GPUI 0.3 桌面端：递归分屏、关系画布（6 槽位 + UML 连线）、跨工程工作台与业务域、ACP Agent 对话 / 设置、四级常驻文档与多节点 Spec、内置调试台。macOS 可编译，需在 Mac 上验证 |
| [clients/web/](../clients/web)、[clients/sdk/](../clients/sdk) | 早期主力客户端。SDK 仍引用已删除的 `/api/domains*`、`/api/plan/*`，需迁移到 `/api/business-domains/*` 与 `codial_module_plan_*` 后才能使用模块/业务域规划 |
| [tests/](../tests)、[tooling/](../tooling) | 跨进程联调、npm 离线安装、性能基准与打包脚本 |

## 3. 当前能力一览

| 能力 | 状态 | 入口 |
| --- | --- | --- |
| 多工程扫描、增量监听（1.5s）、变更影响摘要 | ✅ | [Rust 服务端](./server/Rust服务端.md) |
| L1 静态分类 + 人工 / Agent 裁决（指纹 + 理由 + 证据 ID） | ✅ | [Agent 分类修正](./agent/Agent分类修正.md) |
| L2 功能链路、L3 单工程业务模块（提案 / `apply: true` 一步生效 / 人工锁保护） | ✅ | [功能链路与业务模块](./classification/功能链路与业务模块.md) |
| L4 HTTP / 调用契约匹配 | 已支持 HTTP 出口匹配与功能投影，逐跳反查仍需完善 | [工程架构](./ARCHITECTURE.md) |
| L5 工作台内业务域（`core / support` 角色，Agent 提案禁止引用 `auto:*` 模块） | ✅ | [分层归纳规范](./classification/分层归纳规范.md) |
| MCP Profile 裁剪（`plan / project / classify / module / domain / dev / spec / all`） | ✅ | [静态分析与 Agent 协作规范](./agent/静态分析与Agent协作规范.md) |
| ACP Agent 托管安装、登录 / 登出、原生会话列表、权限三档 | ✅ | [ACP 接入](./agent/README.md) |
| 桌面端规划入口统一收口到右侧详情标题旁（工程详情「✦ 分类」与项目工作台详情「✦ 规划」） | ✅ | [桌面客户端规范](./client/桌面客户端规范.md) |
| L1–L4 解耦分类体系与外挂专家模型路由（`hierarchy` / `UnitClassifyInput v1` / `export-classify`） | ✅ 已落地 | [分类体系与解耦架构简介](./classification/分类体系与解耦架构简介.md) |
| 账号额度 / 用量展示 | ⏸ 待主流 Agent 配齐后统一做 | — |
| Spec 驱动开发 | GPUI 桌面端已支持四级常驻知识、Spec 多文档与任务追踪 | [产品规则](./spec/驱动开发与四级关联设计.md) · [工程落地方案](./spec/Spec驱动开发落地方案.md) |
| Web 端同步新接口、跨设备迁移 | ⏳ | [跨设备迁移设计](./spec/工作区开发记录与跨设备迁移设计.md) |

分析指标、已知限制和测试命令见 [源码事实与分析验收](./classification/源码事实与分析验收.md)。

## 4. 文档地图

| 模块目录 | 职责边界 | 文档 |
|---|---|---|
| 根目录 | 为什么这样设计、整体怎么分层、怎么发布 | [工程架构](./ARCHITECTURE.md) · [构建与发布](./publishing.md) |
| [agent/](./agent/README.md) | ACP 接入、协议与接口、MCP Profile、Agent 协作与分类修正 | **[模块说明](./agent/README.md)** · [协议与接口设计](./agent/协议与接口设计.md) · [静态分析与 Agent 协作规范](./agent/静态分析与Agent协作规范.md) · [Agent 分类修正](./agent/Agent分类修正.md) |
| [classification/](./classification/README.md) | 静态分析、基础分类 → 功能链路 → 业务模块 → 业务域、框架规则、专家模型与验收基线 | **[模块说明](./classification/README.md)**<br>**核心架构**：[分类体系与解耦架构简介](./classification/分类体系与解耦架构简介.md) · [源码事实与分析验收](./classification/源码事实与分析验收.md) · [分层归纳规范](./classification/分层归纳规范.md) · [功能链路与业务模块](./classification/功能链路与业务模块.md) · [静态分类与框架扩展](./classification/静态分类与框架扩展.md) · [模块边界与回归验收](./classification/模块边界与回归验收.md) · [专家模型训练与微调指南](./classification/专家模型训练与微调指南.md)<br>**分类规则**（[rules/](./classification/rules)）：后端 [通用规则](./classification/rules/backend/README.md) · [框架增强](./classification/rules/backend/框架增强规则.md)；前端 [通用规则](./classification/rules/frontend/README.md) · [Web](./classification/rules/frontend/Web.md) · [移动与桌面](./classification/rules/frontend/移动与桌面.md)<br>**验收基线**（[acceptance/](./classification/acceptance)）：[Spring](./classification/acceptance/Spring静态分析验收规范.md) · [FastAPI](./classification/acceptance/FastAPI静态分析验收规范.md) · [Vue 3](./classification/acceptance/Vue3静态分析验收规范.md) |
| [spec/](./spec/README.md) | Spec 四级关联模型、多文档与追踪、常驻状态文档、服务端落地与跨设备备份 | **[模块说明](./spec/README.md)** · [驱动开发与四级关联设计](./spec/驱动开发与四级关联设计.md) · [Spec 关联协作](./spec/Spec关联协作.md) · [Spec 驱动开发落地方案](./spec/Spec驱动开发落地方案.md) · [工作区开发记录与跨设备迁移设计](./spec/工作区开发记录与跨设备迁移设计.md) |
| [client/](./client/README.md) | Codial 客户端自身的 UI、交互与画布设计规范 | **[模块说明](./client/README.md)** · [桌面客户端规范](./client/桌面客户端规范.md) · [画布设计规范](./client/画布设计规范.md) |
| [server/](./server/README.md) | Rust 服务端底座（crate 分层、运行、扫描调度与 HTTP/SSE） | **[模块说明](./server/README.md)** · [Rust 服务端](./server/Rust服务端.md) |

> [!NOTE]
> `classification/rules/` 描述的是**被扫描工程**的前后端分类规则；Codial 自己的客户端规范在 `client/`。旧目录 `analysis/`、`acceptance/`、`classifier/`、`clients/`、`rules/`、`server/acp/` 已统一归并到上述五大模块。

## 5. 已知缺口与下一步

1. 优先建立跨语言的声明与调用基准，补齐 Java 嵌套与合成成员、Python 复杂分派、TypeScript 与 Vue 间接调用。阶段与验收条件见 [工程架构 §4](./ARCHITECTURE.md)。
2. 完善方法职责复核、功能链路、跨工程契约反查和 Agent 规划。每次调整上层结果都要验证底层事实保持稳定。
3. 并行维护 Web / SDK 的业务域与模块接口、macOS 实机验证与打包、ACP 规划质量和用量展示。
