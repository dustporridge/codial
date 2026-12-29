# 生命周期与 Agent 协作

[功能总览](README.md) · [文档格式与验收](文档与验收.md) · [节点关联与状态文档](节点关联与状态文档.md)

本篇追踪一份 Spec 从草稿创建、需求确认、任务执行到人工验收归档的完整状态机，以及它如何与桌面端 Agent 对话和 MCP 工具协作而不锁死会话。

[状态机与定义](../../server/modules/spec/src/explorer/model/mod.rs) 约束阶段流转；[命令执行](../../server/modules/spec/src/explorer/commands.rs) 管理版本并发；[协作存储](../../server/modules/spec/src/explorer/collaboration.rs) 维护 Spec 与会话/提案的关联；[HTTP 入口](../../server/app/src/http/spec.rs) 对外暴露操作。

## 1. 文档构成：2 份必选 + 5 份按需选配

文档类型集中在 [document.rs](../../server/modules/spec/src/explorer/model/document.rs) 声明，并支持中英文模板（`template_for_lang`）：

| 类型 Key | 镜像文件 | 是否必选 | 用途 |
|---|---|---|---|
| `spec` | `requirements.md` | **必选** | 背景、目标、功能需求（`FR`）、验收标准（`AC`）、非目标 |
| `execution` | `development.md` | **必选** | 设计、改造方案、任务清单（`T`）、测试（`V`）、风险与回滚 |
| `ui` | `ui.md` | 选配 | 页面结构、交互与状态、视觉规范引用 |
| `api` | `api.md` | 选配 | API 定义、请求与返回字段、错误码、兼容策略 |
| `data` | `data.md` | 选配 | 表结构变更、迁移脚本、历史数据处理、校验和回滚 |
| `architecture` | `architecture.md` | 选配 | 约束、方案对比、选型理由、影响范围 |
| `deployment` | `deployment.md` | 选配 | 发布步骤、配置变更、发布验证、回滚方案 |

必选文档不可移除；选配文档按需增删，且任何文档写入内容不能为空白。

## 2. 极简四阶段状态机

`Record.stage` 收口为 4 个阶段，围绕「创建 / 修改 / 执行」三个核心动作运转（反序列化边界自动兼容旧记录的 `confirmed` / `review` / `accepted` / `cancelled`）：

| 阶段 | 展示标签 | 进入方式 | 说明 |
|---|---|---|---|
| `Draft` | 待执行 | 创建草稿 | 随时可修改文档与关联节点，可直接触发 `/spec-run` 执行，无需前置确认门槛 |
| `Running` | 执行中 | `run` / `start` 或 Agent `codial_spec_update(markRunning: true)` | 开发与测试阶段，随时可微调文档并实时回写 `T*` 任务勾选与 `V*` 测试结果（`PASS/FAIL`） |
| `Done` | 已完成 | 人工点击「标记完成」，或 `codial_spec_update` 写回全部 `T*` 完成且全部 `V*` 通过时自动流转 | 不再出现在 `/spec-run` 与 `/spec-update` 列表中；支持随时 `reopen` 重开 |
| `Archived` | 已归档 | `archive` | 归档封存不再占活跃列表；支持随时 `reopen` 重新打开 |

所有写入均携带当前 `revision` 做乐观锁并发校验。

## 3. 与 Agent 会话和斜杠指令的协作

桌面端在**任意普通 Agent 会话**中均可调用 Spec 工具，不再强制开启独立 Spec 固定会话或锁定权限模式（[slash.rs](../../clients/desktop/src/ui/app/agent/slash.rs)、[agent.rs](../../clients/desktop/src/ui/app/agent.rs)）：

| 触发方式 | 对应动作模板 | 典型 MCP 工具链路 | 行为特点 |
|---|---|---|---|
| `/spec-create` | `spec_create`（[actions.rs](../../server/app/src/workflows/actions.rs)） | `codial_spec_targets` → `codial_spec_create` | 查真实节点并生成完整 5 节结构草稿，只起草不改业务代码 |
| `/spec-update` | `spec_update` | `codial_spec_get` → `codial_spec_update` | 仅列出 `draft`/`running` Spec，按用户意见修订需求、开发或选配文档 |
| `/spec-run` | `spec_run` | `codial_spec_get` → 实施代码与测试 → `codial_spec_update` | 仅列出 `draft`/`running` Spec；即使 `draft` 也直接开工，全部任务勾选且测试全通过时自动流转为 `done` |
| `/spec-check` | `spec_check` | `codial_spec_get` → `codial_spec_context` / `codial_change_summary` | 列出 `running`/`done` Spec 执行只读核对，不修改业务文件 |

- 桌面端在当前会话触发 `spec_create` / `spec_run` / `spec_check` 时，会记录 `spec_refresh_tabs`，轮次完成后自动刷新 Spec 列表与详情，不切换当前会话标签。
- `LocalSpecs` 的 `spec_links` 与 `spec_proposals` 表（[collaboration.rs](../../server/modules/spec/src/explorer/collaboration.rs)）仍支持将一个会话与某份 Spec 绑定及暂存文档修改提案，供用户在 Spec 面板审阅采纳。

## 4. 回归观察点

- 验证在任意普通对话中输入 `/spec-create` 后，不会新建独立会话标签，也不锁死权限选择器。
- 验证提交过期 `revision`、缺失 `AC` 或 `T` 编号、重复编号或越权退回时的错误提示与状态回滚。
- 在 `server` 目录执行 `cargo test --locked -p codial-spec` 验证状态机、追踪与提案存储。
