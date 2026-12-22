# Spec 服务端接口与存储

[使用路径](./Spec关联协作.md) · [追踪格式](./Spec文档格式规范.md) · [备份与恢复](./工作区开发记录与跨设备迁移设计.md)

每次变更使用独立 ID 和版本。需求与开发文档属于变更，常驻状态文档属于节点。工作区接口与 MCP 的创建约束不同。

## 1. 维护入口

| 位置 | 职责 |
|---|---|
| [领域层](../../server/domain/src/spec.rs) | 版本、阶段、节点身份、手工验证证据。[文档目录](../../server/domain/src/spec/document.rs) 和 [引用分析](../../server/domain/src/spec/trace.rs) 各自独立 |
| [Spec 用例](../../server/application/src/spec.rs) | 解析关联、保存草稿、更新文档、推进状态。[Agent 提案](../../server/application/src/spec_agent.rs) 复用同一份定义与阶段校验 |
| [知识用例](../../server/application/src/knowledge.rs) | 从工作台投影节点事实，校验验收来源，构造有长度限制的 Agent 材料。分析引擎不读取开发文档 |
| [持久化](../../server/infra/src/spec/mod.rs) | Spec 版本与镜像恢复、会话关系、[节点知识和待审提案](../../server/infra/src/spec/knowledge.rs) |
| [HTTP](../../server/server/src/http/spec.rs) | 工作区校验、写入互斥、事件通知。[知识接口](../../server/server/src/http/spec/knowledge.rs) 单独管理只读 ACP 会话 |
| [桌面端](./Spec关联协作.md) | 目录与多对多关联、底部面板、Agent 对话、逐份确认 |

## 2. 实际接口

### Agent 创建独立草稿

- ACP 启动和每轮消息都指定 `scope=workspace`、`profile=spec-plan`。不要复用架构规划的预热连接。历史会话保留规划模式，服务端只注入 Codial MCP。此模式下 Codial 的写工具仅有 `codial_spec_create`，只读运行时也会去掉它。
- `codial_spec_targets(query?)` 按标签查询，返回工作区校验值 `workspaceKey` 和真实的 `targets[].scope`。创建参数仅允许 `workspaceKey`、`title`、`spec`、`execution`、`associations`。每项关联包含 `scope` 和 `role`，至少一个核心节点。N1 起按提交顺序分配。服务端按当前事实重新解析节点和标签。
- 创建前拒绝缺失覆盖、重复编号与失效引用。需求、验收、任务分别写成独立的 Markdown 列表项，例如 `- FR1 发起中断`、`- AC1 [FR1] 同一任务只提交一次`、`- T1 [AC1] [N1] 验证连续点击`。人工编辑的中间草稿仍可不完整。
- 创建返回 `specId`、`stage`、`revision` 和关联节点。响应丢失时先查询目录。同名且定义完全相同的活动草稿重试复用原 ID，其他同名活动记录拒绝覆盖。通过 `codial_spec_get` 或工作区 HTTP 接口回读。创建不会绑定对话、执行任务或写入工程源码。

### 工作区接口

`GET /api/specs` 返回的 `workspace` 用于验证当前工作区。项目工作台使用 `{"kind":"workspace"}`，空工作区也能绑定项目级 Spec。见[项目工作台接口](../server/Rust服务端.md#项目工作台接口)。

| HTTP | 行为 |
|---|---|
| GET /api/workbench | 当前工作区全部工程、模块、连线、业务域与待审提案 |
| GET /api/specs | workspace、targets、list 和 documentTypes。客户端用 key 选择模板，文件名由服务端决定 |
| GET /api/specs?id=… | 当前 record 和 history。加 rev 参数读取指定快照。record.trace 包括节点编号、引用、缺口和错误 |
| POST /api/specs | create、save、associate、document、removeDocument 及状态操作。已有记录带 workspace、id、revision。document 同时提交 document 键和 content 正文 |
| POST /api/specs/link | 绑定、恢复、解绑会话，提交 propose、adopt、reject。section 必须唯一匹配。旧版本只允许拒绝提案 |
| GET /api/knowledge | workspace 和 URL 编码的 scope JSON。返回 target、facts、content、base、stamp、changed 与 proposal |
| POST /api/knowledge | workspace、scope、action。save 要求 content，generate 要求 agentId，可附 specId 与 revision。adopt、reject 需要 proposalId。除拒绝外都校验正文摘要 base 与事实摘要 stamp |

### 状态流转

| 动作 | 条件与结果 |
|---|---|
| `confirm` | 草稿有有效的需求与验收编号，进入 `confirmed` |
| `plan`、`start` | 已确认时保存开发计划或开始实施。检查任务及引用，`start` 进入 `running` |
| `progress` | 保存任务完成情况或验收证据。变更任务进度后重新核对证据 |
| `review`、`return` | 任务全部完成后进入 `review`。退回执行会清空当前验收证据 |
| `accept`、`archive` | 每个 AC 都有人工证据后进入 `accepted`，之后可以归档 |
| `cancel` | 未验收的活动记录可取消 |

修改需求使用 `save`，非草稿阶段会清空当前任务完成状态和证据并退回草稿。仅修改关联使用 `associate`。状态约束以 [Record::advance](../../server/domain/src/spec.rs) 及[应用用例](../../server/application/src/spec.rs)为准。

## 3. 存储与恢复

- 每个 Spec 使用独立的 32 位十六进制 ID。关联由类型和对象 ID 定位，模块键含工程 ID。同一个节点不能重复分配角色。排序、改名与解除关联不复用原编号，重新关联同一节点恢复原编号。
- revisions 保存完整版本与摘要。新镜像使用 schemaVersion 4，需求文件头含 nodeKeys 和关联。旧版 owner、impacts 与 associations 仍能读取。原模块和业务域 spec.md、dev.md 继续从旧档案预览导入，同一来源不重复导入。
- 服务端以工作区锁串行写入，检查所有受影响文件，防止覆盖外部改动。单文件上限 512 KiB。版本和 pending 在一个 SQLite 事务中提交，然后逐个替换镜像。中断后下次可写访问按旧内容和目标内容恢复。外部改动冲突时请先保留副本，再按历史版本恢复镜像。
- 工作台的项目状态文档保存在 `.codial/project.md`，工程和模块使用 `.codial/projects/`，业务域使用 `.codial/domains/`。正文以 Markdown 为准。knowledge 表仅记录上次保存时的事实摘要和当前待审提案。与 Spec 的多版本存储分开。
- 生成阶段释放写锁。Agent 回复后重新校验工作区、节点、原文、事实和 Spec 版本。每个节点独立复核，只有已验收或已归档 Spec 的核心、协作节点可根据其验收证据更新。参考节点仅作背景。生成依据是最近一次加载的分析快照，源码变动后应先刷新分析。

## 4. 旧档案读取

`/api/spec` 和 `/api/spec/finish` 处理旧节点档案。对应的 `codial_spec_read`、`codial_spec_check`、`codial_spec_write` 不能代替独立记录的读写。已有独立 Spec 可以保留原镜像文件名。新记录以 `/api/specs` 返回的 ID 和版本为准，避免按文件名重建关联。
