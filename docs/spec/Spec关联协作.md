# 工作区 Spec 目录与 Agent 对话

## 使用路径

1. 在「工程资源」中选择工程，或在「项目工作台」中选择具体工作台。右侧「节点详情」查看当前节点的状态文档。画布下方的 Spec 面板左栏为工作区 Spec 目录，支持在「当前节点」与「全部」之间切换，提供分组、搜索、新建与关联节点；查看类或方法时沿功能链路定位唯一主模块，无法确定时显示所属工程。
2. 底部面板右栏展示当前 Spec 的标题、关联节点标签，以及需求文档、开发文档和选配文档（按需添加 UI 设计、接口契约、数据变更、架构决策、上线文档）。通过「管理」维护正文、历史、任务及证据。改变已确认的需求需要重新确认。
3. 在独立 Agent 中选择 Spec，恢复已有聊天或从普通会话创建 Spec。用户主动请求节点和文档推荐，核对后再加入。讨论不自动写文档。生成提案后在「文档」审阅差异、采纳或拒绝。先确认需求，再制定开发计划。普通 Split 可继续使用。
4. 「追踪」查看需求到验收、任务和节点的对应关系。用 `[FR1]`、`[AC1]`、`[N1]` 表达引用，编号与正文放在同一行。
5. 在底部「常驻文档」查看节点实时事实与常驻知识。可直接手工编辑或选 Agent 生成初稿。验收后选择关联节点，用最新扫描结果、实际验收证据和已确认文档提出更新，逐份核对差异。保留原知识直到明确采纳。
6. Agent 使用本机配置的供应商，可能向其发送所选工作区的节点名称、代码结构摘要、讨论、文档和证据。使用手工编辑无需 Agent。

## 身份与状态

- 每份 Spec 使用工作区内的稳定 ID。项目范围使用 `workbenchId`，工程使用 `projectId`，业务域使用 `domainId`，模块使用工程与模块组合键。角色为 core、collaborator、reference，允许多个核心。同一节点只能出现一次。
- 目录选择可以查看尚未关联节点的 Spec。节点视图仅展示直接关联的记录，优先恢复本次工作区内上次选择，其次优先进行中、核心关联、最近更新的记录。
- 会话用工作区、Spec ID 和本地 chatId 绑定。临时 ACP sessionId 不作为持久标识。切换工作区丢弃旧回调，消息与待审提案跟随原 Spec。绑定关系和提案保存在 codial/spec.sqlite3，聊天在 codial/chats，文档副本在 .codial/specs。
- 仅修改关联时提交 associate，保留任务进度与验收证据，同时产生新版本，旧提案需要重新生成。修改已确认的需求回到草稿。确认后更新开发方案或选配文档保留需求确认状态。
- 旧 owner 映射为核心，旧 impacts 映射为协作。原有版本与 Markdown 镜像可继续读取，提交新格式后使用 associations。

## 工程边界

| 模块 | 职责 |
|---|---|
| [目录与节点选择](../../clients/desktop/src/ui/app/specs/catalog.rs) | 搜索、分组、节点角色、记录摘要和反向查询 |
| [节点详情](../../clients/desktop/src/ui/app/specs/inspector.rs) | 范围解析、关联列表和多文档阅读与追踪 |
| [记录管理](../../clients/desktop/src/ui/app/specs.rs) | 版本、编辑、历史与验收 |
| [独立 Agent](../../clients/desktop/src/ui/app/collaboration/view.rs) | 普通对话、Spec 选择、讨论、提案复核 |
| [推荐解析](../../clients/desktop/src/ui/app/collaboration/recommend.rs) | 限制候选范围，验证推荐结果 |
| [服务编排](../../server/application/src/spec.rs) | 按稳定标识解析范围、校验版本与节点 |
| [会话与提案](../../server/application/src/spec_agent.rs) | 生成上下文、管理绑定、审核和采纳 |
| [存储](../../server/infra/src/spec/mod.rs) | 版本、历史、多文档校验与恢复 |
| [通用文档组件](../../clients/desktop/src/ui/app/documents.rs) | 正文选择、文档编辑、追踪和差异展示 |
| [常驻文档](../../clients/desktop/src/ui/app/knowledge.rs) | 四级选择、手工编辑和知识提案复核 |

## 操作示例

在量化计算 Spec 中通过「＋ 文档」添加接口契约。将前端与计算服务分别设为协作和核心，查看「追踪」分配的编号。如果服务节点为 N2，在开发文档写入 `- T1 [AC1] [N2] 校验任务参数`。验收后打开该节点的「复核节点知识」，选择 Agent 生成更新，查看原文和改动后决定是否采纳。其他节点独立处理。

## 本地验证

在 server 目录使用已安装的 Node.js 运行下列测试。该测试用隔离的 CODIAL_HOME 和本地模拟 ACP 进程，不需要供应商账号。

~~~powershell
cargo test --offline -p codial-server paired_documents -- --nocapture
~~~

在 `clients/desktop` 目录运行 `cargo test --offline`，检查面板复用、外层分屏、默认记录选择和 Markdown 段落差异。

在 `server` 目录用 `cargo build --offline` 编译调试服务后，回到 `clients/desktop` 运行 `node test-acp.mjs`。脚本创建独立临时工作区，扫描示例工程，分别验证工作台、普通对话和 Spec 关联会话。检查空草稿、提案重开与采纳、解绑、只读 MCP 工具集合、工程事实、知识提案的持久化和采纳。窗口尺寸、输入法及真实 Agent 的回复格式需单独进行桌面体验验收。
