# 工作区 Spec 目录与 Agent 对话

## 使用路径

1. 在左侧「Spec」点「＋」，输入标题和初步需求后保存。可以先不选节点。目录按进行中、已完成、已归档或取消分组，每份记录只出现一次。支持按标题和关联节点名称搜索。
2. 在目录选择一份记录，右侧详情显示关联节点和两份文档。点击「关联节点」可添加多个核心、协作、参考节点。再次点击已选角色可解除关联。修改角色后点击「保存关联」。
3. 从项目、工程、业务域或模块打开「节点详情」，上方保留结构清单，下方展示关联 Spec 和所选文档。点击「关联已有」后选中角色会立即建立关联。也可点击「新建」将当前节点预选为核心。类和方法沿功能链路查找唯一主模块，有歧义时显示工程级记录。
4. 在独立「Agent 对话」点击「选择 Spec」，选中要讨论的记录，选择 Agent 或恢复已绑定会话。普通讨论也可通过「从当前对话新建并绑定」转入新 Spec，只有保存成功才执行绑定。一个 Spec 可切换多个聊天，每个聊天只能绑定一份 Spec。从历史列表选择已绑定聊天时会打开对应的 Spec 并恢复该对话。已经解除关联的聊天不会自动重绑。
5. 「推荐节点」把最多 160 个尚未关联的候选名称、类型和序号随需求发给当前 Agent。推荐结果按本轮序号解析，未知序号、重复项、无效角色均拒绝。点「核对推荐」在详情中检查，用户保存后生效。未提交的建议仅驻留内存。其余节点仍可手动添加。
6. 「发送」用于讨论。「生成需求设计」与「生成开发计划」生成待审提案。在 Agent 面板中切换「讨论」和「文档」，查看差异、采纳或拒绝。选择二级标题可限定本次修订范围。确认设计后才能生成开发计划。历史、手工修改、任务与验收证据放在详情的「更多」中。
7. 同时查看文档和聊天时使用普通 Split。切换画布节点、查看其他 Spec 都不会改绑会话。独立 Agent 的「普通对话」保留原输入和消息。此阶段不自动执行代码或创建 Git 基线。

## 身份与状态

- 每份 Spec 使用工作区内的稳定 ID。节点采用类型和对象 ID，模块使用工程与模块组合键。角色为 core、collaborator、reference，允许多个核心。同一节点只能出现一次。
- 目录选择可以查看尚未关联节点的 Spec。节点视图仅展示直接关联的记录，优先恢复本次工作区内上次选择，其次优先进行中、核心关联、最近更新的记录。
- 会话用工作区、Spec ID 和本地 chatId 绑定。临时 ACP sessionId 不作为持久标识。切换工作区丢弃旧回调，消息与待审提案跟随原 Spec。绑定关系和提案保存在 codial/spec.sqlite3，聊天在 codial/chats，文档副本在 .codial/specs。
- 仅修改关联时提交 associate，保留任务进度与验收证据，同时产生新版本，旧提案需要重新生成。修改已确认的文档内容需确认回到草稿。
- 旧 owner 映射为核心，旧 impacts 映射为协作。原有版本与 Markdown 镜像可继续读取，提交新格式后使用 associations。

## 工程边界

| 模块 | 职责 |
|---|---|
| [目录与节点选择](../../clients/desktop/src/ui/app/specs/catalog.rs) | 搜索、分组、节点角色、记录摘要和反向查询 |
| [节点详情](../../clients/desktop/src/ui/app/specs/inspector.rs) | 范围解析、关联列表和双文档阅读 |
| [记录管理](../../clients/desktop/src/ui/app/specs.rs) | 版本、编辑、历史与验收 |
| [独立 Agent](../../clients/desktop/src/ui/app/collaboration/view.rs) | 普通对话、Spec 选择、讨论、提案复核 |
| [推荐解析](../../clients/desktop/src/ui/app/collaboration/recommend.rs) | 限制候选范围，验证推荐结果 |
| [服务编排](../../server/application/src/spec.rs) | 按稳定标识解析范围、校验版本与节点 |
| [会话与提案](../../server/application/src/spec_agent.rs) | 生成上下文、管理绑定、审核和采纳 |
| [存储](../../server/infra/src/spec/mod.rs) | 版本、历史、双文档校验与恢复 |

## 本地验证

在 server 目录使用已安装的 Node.js 运行下列测试。该测试用隔离的 CODIAL_HOME 和本地模拟 ACP 进程，不需要供应商账号。

~~~powershell
cargo test --offline -p codial-server paired_documents -- --nocapture
~~~

在 `clients/desktop` 目录运行 `cargo test --offline`，检查面板复用、外层分屏、默认记录选择和 Markdown 段落差异。

在 `server` 目录用 `cargo build --offline` 编译调试服务后，回到 `clients/desktop` 运行 `node test-acp.mjs`。脚本创建独立临时工作区，扫描示例工程，分别验证工作台、普通对话和 Spec 关联会话。检查空草稿、提案重开与采纳、解绑、只读 MCP 工具集合。窗口尺寸、输入法及真实 Agent 的回复格式需单独进行桌面体验验收。
