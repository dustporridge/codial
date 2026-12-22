# 桌面端 Spec 与 Agent 协作

## 创建一份独立草稿

1. 选择工作区。涉及已有工程时先扫描，在画布上核对工程、模块和业务域。没有工程时可以从项目工作台开始。
2. 在 Agent 对话中输入 `/`，选择 `/spec-create`，核对 Agent 和模型。在需求中写清目标、约束和验收方式。桌面端使用独立的 `spec-plan` 规划上下文。
3. Agent 通过 `codial_spec_targets` 查找真实节点，再用 `codial_spec_create` 提交两份文档与关联。核对返回的 Spec ID。创建不会自动绑定当前聊天、确认需求或执行任务。
4. 打开中间下方的 Spec 面板。选择记录，切换需求、开发、选配文档及追踪。切换到「节点状态文档」可阅读关联资料。右侧详情独立跟随画布选择。
5. 创建失败时，先检查工作区、核心关联和 [FR、AC、T、N 引用](./Spec文档格式规范.md)。若响应中断，先查询是否已经创建。同名但定义不同的活动记录会阻止覆盖。

## 区分三种后续操作

| 操作 | 作用和边界 |
|---|---|
| 讨论与文档提案 | 已绑定记录的会话使用 `spec` 范围。按工作区、Spec ID 和本地 chatId 核对。正文提案经审核后单独采纳，绑定和提案接口见[服务端实现](./Spec驱动开发落地方案.md) |
| `/spec-run` | 选择 Spec 并请求 Agent 按已确认的开发文档实施。可能修改源码和运行命令，发送前核对范围、分支和工具权限 |
| `/spec-check` | 请求 Agent 对照需求、任务和证据列出已实现、缺失和待验证项。它是核对请求，不会直接完成人工验收 |

平台动作由[桌面指令面板](../../clients/desktop/src/ui/app/agent/slash.rs)选择，[服务端](../../server/app/src/workflows/actions.rs)展开为任务说明。指令提示与 MCP Profile 不能替代操作系统隔离，也不会自动建立 Git 基线或回退代码。第三方 Agent 可能接收讨论内容、所选文档和相关工程摘要。

## 关联和版本

会话持久标识为本地 `chatId`。ACP 的运行时 `sessionId` 会随进程变化。只修改关联使用 `associate`，保留进度并产生新版本。编辑已确认的需求会回到草稿。旧提案失效后，重新读取版本和节点再生成。

## 工程边界

| 模块 | 职责 |
|---|---|
| [目录与节点选择](../../clients/desktop/src/ui/app/specs/catalog.rs) | 搜索、分组、节点角色、记录摘要和反向查询 |
| [节点详情](../../clients/desktop/src/ui/app/specs/inspector.rs) | 范围解析、关联列表和多文档阅读与追踪 |
| [记录管理](../../clients/desktop/src/ui/app/specs.rs) | 版本、编辑、历史与验收 |
| [独立 Agent](../../clients/desktop/src/ui/app/collaboration/view.rs) | 普通对话、Spec 选择、讨论、提案复核 |
| [推荐解析](../../clients/desktop/src/ui/app/collaboration/recommend.rs) | 限制候选范围，验证推荐结果 |
| [服务编排](../../server/modules/spec/src/explorer/commands.rs) | 按稳定标识解析范围、校验版本与节点 |
| [会话与提案](../../server/modules/spec/src/explorer/agent.rs) | 生成上下文、管理绑定、审核和采纳 |
| [存储](../../server/modules/spec/src/explorer/mod.rs) | 版本、历史、多文档校验与恢复 |
| [通用文档组件](../../clients/desktop/src/ui/app/documents.rs) | 正文选择、文档编辑、追踪和差异展示 |
| [常驻文档](../../clients/desktop/src/ui/app/knowledge.rs) | 四级选择、手工编辑和知识提案复核 |

在 server 目录使用已安装的 Node.js 运行下列测试。该测试用隔离的 CODIAL_HOME 和本地模拟 ACP 进程，不需要供应商账号。

~~~powershell
cargo test --offline -p codial-app paired_documents -- --nocapture
~~~

在 `clients/desktop` 目录运行 `cargo test --offline`，检查面板复用、外层分屏、默认记录选择和 Markdown 段落差异。

在 `server` 目录用 `cargo build --offline` 编译调试服务后，回到 `clients/desktop` 运行 `node test-acp.mjs`。脚本创建独立临时工作区，扫描示例工程，分别验证工作台、普通对话和 Spec 关联会话。检查空草稿、提案重开与采纳、解绑、只读 MCP 工具集合、工程事实、知识提案的持久化和采纳。窗口尺寸、输入法及真实 Agent 的回复格式需单独进行桌面体验验收。
