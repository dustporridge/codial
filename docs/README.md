# Codial 文档导航与工程现状

> 本轮架构迁移基线为 `feat/incremental-sync` 上的 `ff0aef5`。各专题的细节以对应文档为准，本页只做总览和导航。

## 1. Codial 是什么

Codial 在本机索引多语言工程。用户即使没有接入 Agent，也应能查清工程声明了什么、方法属于谁、谁在调用它、修改它会影响哪些地方。**开发优先级依次为源码事实准确性、工程职责判断、业务组织与解释。**

| 阶段 | 面向用户的问题 | 分工 |
| --- | --- | --- |
| L0 源码分析 | 有哪些类型、组件、方法和调用？哪些方法值得先看？ | 静态引擎建立符号和关系图，再推断方法职责。Agent 可复核推断 |
| L1、L2、L4 工程分析 | 如何从入口追到核心、出口和其他工程？ | 静态规则提供五类职责、功能链路和契约匹配。分类可修正，调用事实独立保留 |
| L3、L5 业务规划 | 工程内有哪些模块？多个工程怎样共同完成业务？ | 离线提供工程内基础分组，Agent 主导业务规划，人工确认和锁定优先 |

架构与回归检查见[模块边界与回归验收](./analysis/模块边界与回归验收.md)。开发前先读 [源码事实与分析验收](./analysis/源码事实与分析验收.md)，再按 [分层归纳规范](./analysis/分层归纳规范.md) 确认依赖和写入边界。Agent 默认读取结构化证据，缺证据时按 [协作规范](./analysis/静态分析与Agent协作规范.md) 受控补查。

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
| [clients/desktop/](../clients/desktop) | GPUI 0.3 桌面端：递归分屏、关系画布（6 槽位 + UML 连线）、跨工程工作台与业务域、ACP Agent 对话 / 设置、Spec/Dev 文档、内置调试台。macOS 可编译，需在 Mac 上验证 |
| [clients/web/](../clients/web)、[clients/sdk/](../clients/sdk) | 早期主力客户端。SDK 仍引用已删除的 `/api/domains*`、`/api/plan/*`，需迁移到 `/api/business-domains/*` 与 `codial_module_plan_*` 后才能使用模块/业务域规划 |
| [tests/](../tests)、[tooling/](../tooling) | 跨进程联调、npm 离线安装、性能基准与打包脚本 |

## 3. 当前能力一览

| 能力 | 状态 | 入口 |
| --- | --- | --- |
| 多工程扫描、增量监听（1.5s）、变更影响摘要 | ✅ | [Rust 服务端](./server/Rust服务端.md) |
| L1 静态分类 + 人工 / Agent 裁决（指纹 + 理由 + 证据 ID） | ✅ | [Agent 分类修正](./analysis/Agent分类修正.md) |
| L2 功能链路、L3 单工程业务模块（提案 / `apply: true` 一步生效 / 人工锁保护） | ✅ | [功能链路与业务模块](./analysis/功能链路与业务模块.md) |
| L4 HTTP / 调用契约匹配 | 已支持 HTTP 出口匹配与功能投影，逐跳反查仍需完善 | [工程架构](./ARCHITECTURE.md) |
| L5 跨工程业务域（`core / support` 角色，禁止引用 `auto:*` 模块） | ✅ | [分层归纳规范](./analysis/分层归纳规范.md) |
| MCP Profile 裁剪（`plan / project / classify / module / domain / dev / all`） | ✅ | [静态分析与 Agent 协作规范](./analysis/静态分析与Agent协作规范.md) |
| ACP Agent 托管安装、登录 / 登出、原生会话列表、权限三档 | ✅ | [ACP 接入](./server/acp/README.md) |
| 桌面端一键规划：工程行「✦ 规划」、工作台行「✦ 智能规划」 | ✅ | [桌面客户端规范](./clients/桌面客户端规范.md) |
| L1–L4 解耦分类体系与外挂专家模型路由（`hierarchy` / `UnitClassifyInput v1` / `export-classify`） | ✅ 已落地 | [分类体系与解耦架构简介](./classifier/分类体系与解耦架构简介.md) |
| 账号额度 / 用量展示 | ⏸ 待主流 Agent 配齐后统一做 | — |
| Spec 驱动开发 | GPUI 桌面端已支持工作区 Spec 目录、节点多对多关联与人工验收 | [产品规则](./classifier/驱动开发与四级关联设计.md) · [工程落地方案](./server/Spec驱动开发落地方案.md) |
| Web 端同步新接口、跨设备迁移 | ⏳ | [跨设备迁移设计](./server/工作区开发记录与跨设备迁移设计.md) |

分析指标、已知限制和测试命令见 [源码事实与分析验收](./analysis/源码事实与分析验收.md)。

## 4. 文档地图

| 目录 | 回答的问题 | 文档 |
| --- | --- | --- |
| 根目录 | 为什么这样设计、整体怎么分层、怎么发布 | [工程架构](./ARCHITECTURE.md) · [构建与发布](./publishing.md) |
| [analysis/](./analysis) | Codial 如何逐层理解代码，Agent 如何参与 | [源码事实与分析验收](./analysis/源码事实与分析验收.md) · [模块边界与回归验收](./analysis/模块边界与回归验收.md) · [分层归纳规范](./analysis/分层归纳规范.md) · [静态分析与 Agent 协作规范](./analysis/静态分析与Agent协作规范.md) · [功能链路与业务模块](./analysis/功能链路与业务模块.md) · [Agent 分类修正](./analysis/Agent分类修正.md) · [静态分类与框架扩展](./analysis/静态分类与框架扩展.md) |
| [acceptance/](./acceptance) | 各主流框架关闭 Agent 时的静态分析验收基线 | [Spring](./acceptance/Spring静态分析验收规范.md) · [FastAPI](./acceptance/FastAPI静态分析验收规范.md) · [Vue 3](./acceptance/Vue3静态分析验收规范.md) |
| [classifier/](./classifier) | 分类体系解耦架构、驱动开发设计与专家模型训练指南 | [分类体系与解耦架构简介](./classifier/分类体系与解耦架构简介.md) · [驱动开发与四级关联设计](./classifier/驱动开发与四级关联设计.md) · [专家模型训练与微调指南](./classifier/专家模型训练与微调指南.md) |
| [rules/](./rules) | 被分析工程按什么规则分到五类职责 | 后端：[通用规则](./rules/backend/README.md) · [框架增强](./rules/backend/框架增强规则.md)；前端：[通用规则](./rules/frontend/README.md) · [Web](./rules/frontend/Web.md) · [移动与桌面](./rules/frontend/移动与桌面.md) |
| [server/](./server) | 服务端怎么运行，接口与 Agent 接入怎么用 | [Rust 服务端](./server/Rust服务端.md) · [ACP 接入](./server/acp/README.md) · [ACP 协议与接口](./server/acp/协议与接口设计.md) · [知识绑定与研发追踪](./server/知识绑定与研发追踪.md) · [跨设备迁移设计](./server/工作区开发记录与跨设备迁移设计.md) |
| [clients/](./clients) | 客户端 UI 必须遵守的约束（开发新客户端时先读） | [桌面客户端规范](./clients/桌面客户端规范.md) · [画布设计规范](./clients/画布设计规范.md) |

> [!NOTE]
> `rules/` 描述的是**被扫描工程**的前后端分类规则；Codial 自己的客户端规范在 `clients/`。旧路径 `docs/front`、`docs/backend`、`docs/dev` 已拆分到上述目录。

## 5. 已知缺口与下一步

1. 优先建立跨语言的声明与调用基准，补齐 Java 嵌套与合成成员、Python 复杂分派、TypeScript 与 Vue 间接调用。阶段与验收条件见 [工程架构 §4](./ARCHITECTURE.md)。
2. 完善方法职责复核、功能链路、跨工程契约反查和 Agent 规划。每次调整上层结果都要验证底层事实保持稳定。
3. 并行维护 Web / SDK 的业务域与模块接口、macOS 实机验证与打包、ACP 规划质量和用量展示。

[桌面端 Spec 目录与 Agent 对话](./clients/Spec关联协作.md) 说明多节点关联、会话绑定、提案确认与回归场景。
