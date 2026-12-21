# Spec 驱动开发落地方案

## D1–D10 实施基线

| 阶段 | 职责 | 验收条件 |
|---|---|---|
| D1 | 领域层定义常驻知识、变更文档类型、任务和验收证据 | 分析快照不能覆盖人工维护的内容 |
| D2 | 项目、工程、业务域、模块各一份常驻 Markdown | 独立读写，版本冲突时拒绝覆盖，兼容旧路径 |
| D3 | SQLite 保存版本，Markdown 按文档类型生成镜像 | 新增、修改、移除、崩溃恢复和旧版本读取 |
| D4 | 服务端提供模板和文档元数据 | 需求与开发常驻，每种选配文档最多一份 |
| D5 | 桌面底部面板共享阅读、编辑、历史与差异组件 | 不新增分屏类型，保留独立对话 |
| D6 | Agent 结合讨论推荐节点与选配类型 | 未知项不能采用，用户确认前不改文档 |
| D7 | 通用文档提案 | 按类型和版本预览、局部修订、采纳或拒绝 |
| D8 | FR、AC、T 与节点的追踪 | 显示引用与覆盖缺口，错误引用不能进入执行 |
| D9 | 根据实时事实生成常驻知识初稿 | 与人工维护内容分区，先审阅再保存 |
| D10 | 根据已验收 Spec、证据及最新事实更新知识 | 逐节点复核、拒绝或应用，过期提案不可覆盖新内容 |

### 数据与交互

- 当前桌面布局见[操作说明](./Spec关联协作.md)。Spec 归工作区，多节点角色独立管理。常驻知识记录已实现的系统，Spec 保存一次需求的决策与验收。旧版 spec/dev 可预览导入。
- 新建记录在 `.codial/specs/<id>/` 存放 requirements.md、development.md。旧记录保留 spec.md、execution.md。API 保留 spec、execution 两个基础键，选配正文由 supplements 管理。新增类型统一登记模板、标题、文件名和提示，文件名不接受客户端路径。
- 需求文档覆盖背景、目标、需求、验收与非目标。开发文档说明方案、任务、验证标准、风险与回滚。按需添加 ui.md、api.md、data.md、architecture.md、deployment.md。移除选配文档保留历史。确认需求前不启动开发，已验收记录保持只读。
- 追踪示例为 `- FR1 手动发起计算`、`- AC1 [FR1] 重复操作只发起一次`、`- T1 [AC1] [N1] 添加幂等校验`。节点编号在本 Spec 内稳定，不按当前排序重新分配。缺失链接提示补齐，历史 AC/T 格式继续支持。任务完成状态及人工证据在 SQLite 中单独维护。
- 备份工作区时需同时保留 .codial、codial/spec.sqlite3 和 codial/chats。当前以 SQLite 版本记录为准，文件外部变化触发冲突保护。完整备份范围见[恢复说明](./工作区开发记录与跨设备迁移设计.md)。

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

Spec 在 draft 阶段允许不完整，confirm 校验需求与验收条目。规划会话可在新建时一并附上待审开发方案。已绑定 Spec 的开发文档提案仍需先确认需求。start 检查任务编号、节点与显式引用，进入 running。progress 保存任务完成情况或证据，任务变化清空现有证据。review 要求任务全部完成，accept 要求每项 AC 有人工证据。accepted 可归档，修改需求需重新确认。历史证据保留在对应快照中。Agent 不能代替人工验收。

## 3. 存储与恢复

- 每个 Spec 使用独立的 32 位十六进制 ID。关联由类型和对象 ID 定位，模块键含工程 ID。同一个节点不能重复分配角色。排序、改名与解除关联不复用原编号，重新关联同一节点恢复原编号。
- revisions 保存完整版本与摘要。新镜像使用 schemaVersion 4，需求文件头含 nodeKeys 和关联。旧版 owner、impacts 与 associations 仍能读取。原模块和业务域 spec.md、dev.md 继续从旧档案预览导入，同一来源不重复导入。
- 服务端以工作区锁串行写入，检查所有受影响文件，防止覆盖外部改动。单文件上限 512 KiB。版本和 pending 在一个 SQLite 事务中提交，然后逐个替换镜像。中断后下次可写访问按旧内容和目标内容恢复。外部改动冲突时请先保留副本，再按历史版本恢复镜像。
- 工作台的项目状态文档保存在 `.codial/project.md`，工程和模块使用 `.codial/projects/`，业务域使用 `.codial/domains/`。正文以 Markdown 为准。knowledge 表仅记录上次保存时的事实摘要和当前待审提案。与 Spec 的多版本存储分开。
- 生成阶段释放写锁。Agent 回复后重新校验工作区、节点、原文、事实和 Spec 版本。每个节点独立复核，只有已验收或已归档 Spec 的核心、协作节点可根据其验收证据更新。参考节点仅作背景。生成依据是最近一次加载的分析快照，源码变动后应先刷新分析。

## 4. 兼容旧档案

| 数据 | 读取入口 | 处理方式 |
|---|---|---|
| 旧模块或业务域的 `spec.md`、`dev.md` | 桌面「常驻文档 → 旧档案」，HTTP `/api/spec` | 同一节点当时的需求与开发清单按 change 配对。旧归档在各自的 archive 目录，导入独立 Spec 时保留原文件 |
| 旧独立 Spec 的 `spec.md`、`execution.md` | HTTP `/api/specs` | 继续使用原 ID 和原镜像路径，可添加选配文档 |
| 新独立 Spec 的 `requirements.md`、`development.md` | HTTP `/api/specs` | 每次修改产生版本，版本包含当时的关联和选配正文 |

[旧接口](../../server/infra/src/spec/legacy.rs)仍解析旧清单的复选框，向工作台投影进度。`POST /api/spec/finish` 归档后将旧清单重置为 idle。旧 MCP 工具 `codial_spec_read`、`codial_spec_check`、`codial_spec_write` 继续服务这组档案。独立 Spec 使用 `codial_spec_get` 和 `codial_spec_context` 读取记录和上下文，人工提交与验收走工作区接口。

## 5. 后续规划

以下能力尚未接入当前执行流程。

1. **执行授权与回退**。按仓库记录 HEAD、未提交改动与允许写入的范围。将每次执行绑定到确认过的 Spec 版本，预览实际补丁。回退只处理该轮变更，保留用户原有修改。
2. **任务执行与自动验证**。记录尝试次数、依赖、退出码、环境、超时和脱敏日志。文档里的命令需用户授权后运行。区分 Agent 报告、自动测试证据和人工验收结果。
3. **影响分析与跨设备恢复**。比较执行前后的扫描快照，标出受影响的工程和模块，保留逐节点审核。跨设备设计见[工作区备份与迁移](./工作区开发记录与跨设备迁移设计.md)。

当前回归命令见[桌面验收](./Spec关联协作.md)。接入执行前需增加跨仓库冲突、执行中断、重试与部分回退测试。
