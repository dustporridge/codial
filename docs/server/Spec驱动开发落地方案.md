# Spec 驱动开发落地方案

## 当前版本 · 桌面端人工管理

桌面端已支持工作区 Spec 目录、多节点关联与[Agent 文档协作](../clients/Spec关联协作.md)。下方第 1–6 节保留演进设计，接口、表结构和自动化能力以本节为准。

1. 从左侧 Spec 目录新建，允许先保存没有节点的草稿。在节点详情中关联已有记录、调整角色或新建。独立 Agent 对话可选择 Spec、恢复会话、推荐关联节点并生成提案。查阅其他节点不会切换讨论对象。
2. 编辑需求设计和开发验证两份 Markdown。每个验收标准独立写一行，例如 `- AC1 重复提交只创建一个任务`。任务写为 `- T1 检查重复提交`。编号使用数字，保持唯一。可先保存不完整草稿。
3. 确认设计后开始手工执行。在「开发验证」逐项勾选任务，全部完成后提交验收，逐条填写人工证据并确认通过，最后归档。也可退回执行或取消开发。修改已确认定义会重新进入草稿，变更任务完成情况会清空当前证据。历史快照仍保留。
4. 旧版模块或业务域范围内点「旧记录」，选择原文整理为草稿。旧版设计需要手动移入需求设计，旧复选框不作为验收结果。相同来源内容不可重复导入，原文件与旧 MCP 工具继续独立工作。
5. 工作区内同时备份 `.codial/specs/<id>/` 和 `codial/spec.sqlite3`。当前以 SQLite revisions 保留完整版本，pending 恢复双文件写入，spec.md 和 execution.md 是受保护的定义副本。请在面板内编辑。检测到外部修改会停止写入，暂未提供外部合并及仅从 Markdown 重建数据库。

[服务端](../../server/server/src/http/spec.rs) 使用 GET /api/specs 加载工作区和摘要，按 id 读取详情和版本列表，按 id、rev 读取历史快照，按 legacy 查询旧记录。POST /api/specs 携带工作区键、action、已有对象的 id 与 revision。当前使用单一递增版本做并发校验，列表在桌面端筛选。冲突时保留编辑框，先复制草稿再刷新。旧版工作台进度和 MCP 不自动写入新记录。

后续再实施自动任务依赖、检查命令、Agent 代码执行、Git 基线、跨仓库回退和自动验收证据。产品语义见[归属与关联](../classifier/驱动开发与四级关联设计.md)。

## 1. 从现有实现演进

旧版 [legacy.rs](../../server/infra/src/spec/legacy.rs) 集中了路径、模板、锁、进度、写入和归档。[HTTP](../../server/server/src/http/analysis.rs) 与 [MCP](../../server/server/src/mcp.rs) 调用同一 handle。工作台读取 progress，[增量通知](../../server/server/src/http/incremental.rs) 使用文档戳。桌面端 [面板](../../clients/desktop/src/ui/app/spec.rs) 直接处理文档和清单。

目前模块或业务域目录各有一对当前文件，change 配对，finish 归档后重置。直接增加两种路径会延续每个目录只有一个当前变更的限制。先把身份从路径中分离，再扩展四种入口。保持 Rust 工作区和独立客户端构建方式，首期无须新增服务或 crate。

## 2. 模块职责与依赖

| 目标位置 | 职责与可独立测试的边界 |
|---|---|
| server/domain/src/spec/ | model、scope、workflow、verification。强类型 ID、归属、任务依赖、状态转换、验收条件。输入值对象，输出决策或领域错误 |
| server/application/src/spec/ | commands、queries、ports、projection。用例编排、权限、版本校验、范围解析、进度聚合。定义 SpecStore、ScopeResolver、RunStore、Verifier、ChangeTracker 接口 |
| server/infra/src/spec/ | markdown、files、sqlite、legacy。格式转换、文件锁、版本快照、事务、恢复和旧档案导入 |
| server/server/src/http/spec.rs 与 mcp/spec.rs | 请求转换、调用者身份、权限映射、错误响应、事件发布。旧路由保留兼容适配 |
| clients/desktop | 各自维护 API 适配和视图。共用响应样例与契约测试，服务端返回可执行动作及禁用原因 |
| server/engine | 继续提供声明、调用、链路和变更事实。由 Application 将事实映射到 Spec，Engine 不读取开发文档 |

ScopeResolver 复用 application 的 business、portfolio 和查询投影。将原始 JSON 的字段解释集中在适配层，特别区分分析结果中的模块集合和 businessDomains。Agent 模块只负责会话、授权和执行，Spec 只保存 runId 与会话引用。未接 Agent 时用户仍能手工创建、编辑、验证和归档。

## 3. 身份、文件与持久化

- 工作区内生成不可变 specId（32 位十六进制字符串）。归档、改名、调整关联均沿用 ID。
- associations 保存零至多条关联。scope 使用 workspace、project、domain、module，模块需要 projectId 和 moduleId。role 使用 core、collaborator、reference。仅修改关联时提交 action=associate 和完整的 associations、workspace、id、revision，保留任务状态。旧版 owner 与 impacts 继续可读。
- 保留四种知识档案原路径。新开发文件固定在 .codial/specs/<specId>/spec.md 和 execution.md。归档冻结版本，列表按状态过滤，无需移动或重置文件。
- 例示 spec.md 文件头，示例 ID 代表解析后的稳定键。

~~~yaml
---
schemaVersion: 3
specId: 01940000000070008000000000000001
title: 手动触发量化计算
associations:
  - {scope: {kind: domain, domainId: d1}, role: core, label: 量化计算}
  - {scope: {kind: module, projectId: p1, moduleId: m1}, role: core, label: 计算引擎}
  - {scope: {kind: project, projectId: p2}, role: collaborator, label: 应用中台}
---
~~~

spec.md 保存需求 REQ、验收标准 AC、范围与设计。execution.md 文件头保存相同 specId、schemaVersion 和基于的设计版本。任务与验证计划使用带稳定 ID 的结构化块，正文允许自由编辑。引用按 ID 解析，移动标题或任务顺序不改变身份。

~~~yaml
tasks:
  - {id: T1, requirements: [REQ1], target: {projectId: p1, moduleId: m1}, dependsOn: []}
  - {id: T2, requirements: [REQ1], target: {projectId: p2, moduleId: m2}, dependsOn: [T1]}
checks:
  - {id: V1, covers: [AC1], tasks: [T1, T2], mode: integration, profile: submit-task}
~~~

Markdown 是定义的权威来源。运行状态、批准、验收和证据由独立的 codial/spec.sqlite3 管理，执行摘要投影回 execution.md 的生成区，用户修改生成区不产生通过记录。数据库按版本迁移，随工作区备份，不能按分析缓存清理。缺失运行库时可从文档恢复定义，历史确认和验证标为未知。

| 表组 | 关键约束 |
|---|---|
| specs、spec_refs、tasks、checks | 从文档重建。主键含 specId，引用按类型、工程、对象建立反向索引，按 Spec 去重分页 |
| revisions、events、approvals | 保存双文档版本、操作者、理由与确认摘要。事件按 Spec 单调递增，命令 ID 唯一 |
| runs、task_runs、evidence | 每次尝试单独记录，关联任务、AC、环境、命令、退出码、源码摘要和脱敏日志引用 |
| baselines、changes、pending_writes | 分仓库基线、实际补丁、双文件写入恢复记录 |

沿用 512 KiB 单文件限制、路径逐段校验、拒绝链接和重解析点、BLAKE3 及 .spec.lock。请求只传 ID。写入流程为锁内重读两文件并比对预期版本，保存旧版和目标内容到持久化写入日志，临时文件逐个替换，在 SQLite 事务中更新投影、事件并完成日志，提交后才通知客户端。读取先检查未完成日志。重启时仅补写匹配旧摘要的文件，遇到第三方编辑保留双方版本并报告冲突。外部编辑通过重读触发校验，解析失败显示上个有效版本并暂停执行。

## 4. 生命周期和执行约束

1. draft → confirmed。允许草稿不完整。用户确认需求、AC、设计和范围摘要。范围与可写目录分开授权。
2. confirmed → ready。生成计划，检查重复 ID、未知引用、任务依赖环、每条 AC 的验证方式和执行目标。任务为空的纯人工验证需明确记录。
3. ready → running。逐仓库记录 HEAD 和未提交改动，优先隔离 worktree。未隔离时确认可写集，重叠写入排队。Agent 只获得当前任务和所需上下文。超范围变更暂停复核。
4. running → verifying → review。由服务端运行已批准的工程检查配置，保留超时、取消和失败。文档内命令只作为建议。自动检查须有对应版本的有效证据，人工项可在 review 中确认。失败回到执行，重试保留旧记录。
5. review → accepted → archived。用户逐项确认，未覆盖、失败、过期均阻止接受。记录交付版本后增量扫描，生成知识更新差异，由用户选择应用。归档只读，后续变更创建关联 Spec。

运行可暂停或取消，进程中断标为 interrupted，恢复前核对已有副作用。撤销按任务或 Spec 预览补丁并检查后续编辑，冲突时停止。多仓库逐项报告，数据库等外部副作用需独立恢复方案。

设计或范围变化撤销旧确认，计划改变重新校验依赖和受影响的检查。验收绑定到设计、计划、源码和检查配置摘要，生成区刷新不改变计划摘要。首版源码变化使对应仓库及依赖检查失效，依赖不明时全部重验。后续再按可靠的调用与契约关系缩小范围。

## 5. 统一服务契约

| 新 HTTP 接口 | 作用 |
|---|---|
| GET /api/specs?scopeKind=module&projectId=p1&moduleId=m1&relation=any | relation 支持 core、collaborator、reference、any，按更新时间和 ID 游标分页 |
| POST /api/specs | 基于 title 和可选 associations 创建，返回 ID 和初始文档 |
| GET /api/specs/{id} | 双文档、revision、stateVersion、允许动作、各 AC 证据及失效引用 |
| PUT /api/specs/{id}/documents | 提交修改的文档和预期双文档版本，返回新的聚合版本 |
| POST /api/specs/{id}/actions | confirm、start、pause、retry、verify、accept、archive、cancel 等显式命令 |
| GET /api/specs/{id}/runs | 按任务、尝试和检查查看分页记录 |

变更请求携带 commandId 及已有对象的 expectedRevision、expectedStateVersion。相同命令重放返回原结果，重用 ID 且内容不同则拒绝。冲突返回 409 和当前版本，计划错误返回 422 及字段位置，未授权返回 403。复用现有 SSE 发送 spec.changed 摘要，客户端按 ID 刷新，断线按版本补读。仅改变文档时不触发全工程扫描。

MCP 保留原 codial_spec_read/check/write 参数语义。新工具按 ID 分离 list、get、propose、report_task、request_check，沿用 profile 权限和分页。ACP 负责会话传输，切换 Agent 时从服务端读取已确认版本、未完成任务和证据。Agent 报告与服务端实测分开，用户确认和最终验收仅由用户操作触发。

## 6. 迁移与交付顺序

| 阶段 | 交付内容 | 完成条件 |
|---|---|---|
| S1 现状回归与拆分 | 固定模块、域、任务挂载、归档、增量戳与 MCP 响应样例，按第 2 节拆出旧逻辑 | 旧桌面端与工具原样可用，扫描结果不变 |
| S2 独立档案 | 四类关联节点、双文档、读写恢复、反向查询、旧记录预览导入 | 同模块两个 Spec 可并存，跨域仅一份，重启与外部编辑不丢数据 |
| S3 最小可用闭环 | 桌面端四入口、列表、编辑确认、人工任务与证据、验收归档 | 不接 Agent 可完成一次变更，旧记录可查，冲突不覆盖 |
| S4 安全执行 | Git 基线、写入范围、执行日志、补丁预览与恢复，再接 ACP 和 MCP 任务执行 | 用户原改动可保留，取消、断线和重试不重复执行已完成任务 |
| S5 自动验证 | 编译、类型检查、测试适配器与 AC 证据，支持失败修复后重验 | 修改代码后旧结果过期，Agent 勾选无法替代测试 |
| S6 影响与知识更新 | 对照开发前后快照、跨工程影响、知识更新提案 | 用 frontend、backend、quantor、collector 验收，未涉及工程无意外改动 |

迁移先枚举模块、域的当前与 archive 记录，跳过空闲模板。以原相对位置、change 和归档批次建立唯一导入映射，摘要用于检测源文件变化。旧 dev.md 的设计候选进入 spec.md，任务和测试进入 execution.md。解析不确定时保留原文待复核，旧勾选仅作历史声明。保留原文件，重复导入不复制，域挂载进度不重复导入为模块 Spec。切换前旧版可写，切换后旧接口只读并对写入返回明确升级提示，禁止双写或默认选择最新 Spec。

每阶段在 server 下运行 cargo test --workspace --offline，并按[回归验收](../analysis/模块边界与回归验收.md)比对四工程冷暖扫描。增加临时工作区故障注入测试，覆盖双文件替换中断、并发编辑、同名模块、对象删除、失效证据和部分回退。客户端独立验证同一批契约样例。

首个交付里程碑为 S1–S3。先证明同模块多变更、跨工程单份归档和人工验收可独立工作，再引入自动代码执行。

[桌面端 Spec 目录与 Agent 对话](../clients/Spec关联协作.md) 说明多节点关联、会话绑定、提案确认与回归场景。
