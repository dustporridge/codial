# Spec · 功能总览与实现分析

[总览](../README.md) · [文档格式与验收](文档与验收.md) · [节点关联与状态文档](节点关联与状态文档.md) · [生命周期与 Agent 协作](生命周期与Agent协作.md)

每次需求变更创建一份 Spec；工作区与工程两层节点默认维护常驻状态文档（底层存储亦支持模块级及历史业务域文档的只读/兼容保留）。一份 Spec 可以关联多个节点，同一节点也可以关联多份 Spec。

## 现状地图

| 专题 | 文档 | 覆盖内容 |
|---|---|---|
| 01 文档格式与追踪语法 | [文档与验收](文档与验收.md) | 2 份必选 + 5 份选配文档、`FR/AC/T/N` 编号规则与验收操作速查 |
| 02 节点关联与常驻文档 | [节点关联与状态文档](节点关联与状态文档.md) | `Core/Collaborator/Reference` 关联角色、工作区与工程两层默认状态文档同步及历史兼容、冲突检测与提案审核 |
| 03 状态机与 Agent 协作 | [生命周期与 Agent 协作](生命周期与Agent协作.md) | 7 阶段状态机门禁、`/spec-create` / `/spec-run` / `/spec-check` 协作链路 |

## 桌面端流程

1. 选择工作区。已有工程先扫描并核对目标模块；全新项目可先关联项目工作台。
2. 在任意 Agent 会话中输入 `/spec-create`，说明目标、范围、验收标准与非目标。Agent 通过 `codial_spec_targets` 查询真实节点，再用 `codial_spec_create` 创建独立草稿（不会强制新开会话或锁定权限模式）。
3. 点击画布右上角的折叠/展开按钮打开画布内右侧子 Pane，在顶部 **「节点详情 / Spec」** 之间一键切换（保留架构画布，支持拖拽左边缘调宽，通过顶部下拉快速切换当前节点或全部工作区 Spec），核对需求、开发方案、关联节点、测试与追踪缺口。
4. `/spec-run` 请求 Agent 实施改造，`/spec-check` 对照任务和证据检查缺口，最终由人工验收。
5. 验收后逐个复核关联核心/协作节点的常驻状态文档，对比差异后采纳或拒绝更新。

## 核心代码与回归入口

| 核对点 | 当前代码位置 | 回归时观察什么 |
|---|---|---|
| 文档类型与中英模板 | [document.rs](../../server/modules/spec/src/explorer/model/document.rs) | 必选文档不可删除，选配文档可按需增删 |
| 追踪与 7 阶段状态机 | [model/mod.rs](../../server/modules/spec/src/explorer/model/mod.rs)、[trace.rs](../../server/modules/spec/src/explorer/model/trace.rs) | 缺失 AC/T 或引用错误时阻止推进，`return` 清空旧证据 |
| 4 层节点状态文档 | [notes.rs](../../server/modules/spec/src/knowledge/notes.rs)、[proposals.rs](../../server/modules/spec/src/knowledge/proposals.rs) | 外部编辑触发冲突校验，`Reference` 节点不可被 Spec 更新 |
| 协作绑定与桌面面板 | [collaboration.rs](../../server/modules/spec/src/explorer/collaboration.rs)、[specs.rs](../../clients/desktop/src/ui/app/specs.rs) | 改关联不丢进度，任意会话执行 Spec 工具后自动刷新面板 |

编辑前读最新版本，遇到版本冲突时重新拉取记录与节点。文档版本不承担源码回退，代码改动单独通过 Git 管理。
