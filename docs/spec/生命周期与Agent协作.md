# 生命周期与 Agent 协作

[功能总览](README.md) · [文档格式与验收](文档与验收.md) · [节点关联与状态文档](节点关联与状态文档.md)

本篇追踪一份 Spec 从草稿创建、需求确认、任务执行到人工验收归档的完整状态机，以及它如何与桌面端 Agent 对话和 MCP 工具协作而不锁死会话。

[状态机与定义](../../server/modules/spec/src/explorer/model/mod.rs) 约束阶段流转；[命令执行](../../server/modules/spec/src/explorer/commands.rs) 管理版本并发；[协作存储](../../server/modules/spec/src/explorer/collaboration.rs) 维护 Spec 与会话/提案的关联；[HTTP 入口](../../server/app/src/http/spec.rs) 对外暴露操作。

## 1. 文档构成：2 份必选 + 5 份按需选配

文档类型集中在 [document.rs](../../server/modules/spec/src/explorer/model/document.rs) 声明，并支持中英文模板（`template_for_lang`）：

| 类型 Key | 镜像文件 | 是否必选 | 用途 |
|---|---|---|---|
| `spec` | `requirements.md` | **必选** | 背景、目标、功能需求（`FR`）、验收标准（`AC`）、不做什么 |
| `execution` | `development.md` | **必选** | 设计方案、任务清单（`T`）、测试标准、风险、回滚 |
| `ui` | `ui.md` | 选配 | 页面结构、交互与状态、视觉规范引用 |
| `api` | `api.md` | 选配 | API 定义、请求与返回字段、错误码、兼容策略 |
| `data` | `data.md` | 选配 | 表结构变更、迁移脚本、历史数据处理、校验和回滚 |
| `architecture` | `architecture.md` | 选配 | 约束、方案对比、选型理由、影响范围 |
| `deployment` | `deployment.md` | 选配 | 发布步骤、配置变更、发布验证、回滚方案 |

必选文档不可移除；选配文档按需增删，且任何文档写入内容不能为空白。

## 2. 七阶段状态机与门禁

`Record.stage` 定义 7 个阶段，所有跃迁均经 [Record::advance](../../server/modules/spec/src/explorer/model/mod.rs#L118) 与 [trace.rs](../../server/modules/spec/src/explorer/model/trace.rs) 校验：

| 阶段 | 进入动作 | 前置校验门禁 |
|---|---|---|
| `Draft` | 创建草稿 | 标题、基础文档与节点关联有效；Agent 创建要求 `trace.errors` 与 `trace.gaps` 均为空且含至少一个核心节点 |
| `Confirmed` | `confirm` | 需求文档无非法编号/引用，且至少包含一条 `- AC1 ...` 验收标准 |
| `Running` | `start`（可先 `plan`） | 追踪无错误，且开发文档至少包含一条 `- T1 ...` 任务 |
| `Review` | `review` | 所有任务 `T*` 均已标记完成（`done`） |
| `Accepted` | `accept` | 追踪无错误，且每条 `AC*` 均具备非空人工验证证据（`evidence`） |
| `Archived` | `archive` | 已验收后归档封存 |
| `Cancelled` | `cancel` | 终止不再执行的 Spec |

若验收阶段发现问题，可执行 `return` 退回 `Running`——退回动作会**清空既有验收证据**，确保返工后重新实测取证。所有修改均需携带当前 `revision` 做乐观锁并发校验。

## 3. 与 Agent 会话和斜杠指令的协作

桌面端在**任意普通 Agent 会话**中均可调用 Spec 工具，不再强制开启独立 Spec 固定会话或锁定权限模式（[slash.rs](../../clients/desktop/src/ui/app/agent/slash.rs)、[agent.rs](../../clients/desktop/src/ui/app/agent.rs)）：

| 触发方式 | 对应动作模板 | 典型 MCP 工具链路 | 行为特点 |
|---|---|---|---|
| `/spec-create` | `spec_create`（[actions.rs](../../server/app/src/workflows/actions.rs)） | `codial_spec_targets` → `codial_spec_create` | 查真实节点并生成完整 5 节结构草稿，只起草不改业务代码 |
| `/spec-run` | `spec_run` | `codial_spec_get` / `codial_spec_context` → 实施代码与测试 | 按 Spec 任务清单在当前会话权限下实施修改 |
| `/spec-check` | `spec_check` | `codial_spec_get` → 核对任务进度与 AC 证据缺口 | 对照代码与证据给出验收检查报告，最终仍由人工点击验收 |

- 桌面端在当前会话触发 `spec_create` / `spec_run` / `spec_check` 时，会记录 `spec_refresh_tabs`，轮次完成后自动刷新 Spec 列表与详情，不切换当前会话标签。
- `LocalSpecs` 的 `spec_links` 与 `spec_proposals` 表（[collaboration.rs](../../server/modules/spec/src/explorer/collaboration.rs)）仍支持将一个会话与某份 Spec 绑定及暂存文档修改提案，供用户在 Spec 面板审阅采纳。

## 4. 回归观察点

- 验证在任意普通对话中输入 `/spec-create` 后，不会新建独立会话标签，也不锁死权限选择器。
- 验证提交过期 `revision`、缺失 `AC` 或 `T` 编号、重复编号或越权退回时的错误提示与状态回滚。
- 在 `server` 目录执行 `cargo test --locked -p codial-spec` 验证状态机、追踪与提案存储。
