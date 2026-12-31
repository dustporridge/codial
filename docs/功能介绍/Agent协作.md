# Agent 协作

[功能介绍首页](README.md) · [代码理解与分类](代码理解与分类.md) · [Spec 驱动开发](Spec驱动开发.md) · [UI 设计模式](UI设计模式.md) · [工作台与桌面端](工作台与桌面端.md)

**一句话**：在一个工作台里接入并管理多种编码 Agent。同一个会话里随时换 Agent 接力，Agent 通过 MCP 读取真实工程事实，再用斜杠指令驱动分类、Spec 与 UI 修改。

## 解决什么问题

- 每个 Agent 一个终端或一个 App，安装、登录、配置各管各的。
- 换一个 Agent 就要重新交代上下文，前面的对话白聊了。
- Agent 不了解多仓库项目的结构，只能自己翻文件、靠猜。

## 功能清单

### 1. 多 Agent 接入与托管

| 能力 | 说明 |
|---|---|
| **ACP 统一接入** | Antigravity、Codex、Claude Code、Gemini CLI、OpenCode、GitHub Copilot CLI、Qwen Code、CodeBuddy Code、Kimi Code、MiniMax、Qoder 共 11 种，以及其他 ACP 兼容 Agent |
| **托管安装** | 设置页一键安装 CLI / ACP 适配器，实时查看安装日志；按版本隔离，不写入系统全局 PATH；支持卸载清理 |
| **认证检测** | 检测并尝试复用本机已有认证，或引导登录 |
| **环境探测** | 自动探测 nvm / fnm / mise 管理的 Node 与 npm |
| **设置页** | 按 全部 / 已安装 / 未安装 / 自定义 筛选 Agent，支持搜索；可配置公共 MCP 服务与 Skill（导入 `SKILL.md`），并限定适用的 Agent |

### 2. 模型、能力与权限

- 对话区可直接选择 Agent、模型、模型专属选项和权限模式。每个 Agent 的偏好独立记忆，重启后自动恢复。
- 权限分为工作区、Profile、只读、自动审批与临时授权；Agent 发起的工具调用与提问以卡片形式展示并审批。

### 3. 主会话 + 子会话：换 Agent 不丢上下文

```mermaid
flowchart LR
    M["主会话 A<br/>完整可见对话"] --> A1["Gemini 子会话"]
    M --> A2["Codex 子会话"]
    M --> A3["Claude Code 子会话"]
    A2 -. "首次接手：读取历史并生成共享记忆" .-> M
    A1 -. "切回：只补读新增部分" .-> M
```

- **主会话**保存用户看到的完整对话；每个 Agent 在主会话下有自己的**原生子会话**。
- 切换 Agent 发送时，Codial 判断该 Agent 已同步到哪一条。有差距就让接手的 Agent 先读取并总结缺失的历史，**由 Codial 校验交接完成后**再执行正式请求；已同步则直接发送。
- **共享记忆**在交接成功时更新，下一个 Agent 少读历史，主会话仍保留完整对话。
- 切回原 Agent 时优先恢复原生子会话（`session/load`），不可用时自动重建。

### 4. 会话历史抽屉与分支图

- 对话区顶部一键展开会话历史抽屉，支持搜索、重命名、删除（二次确认）。选中会话后打开对应标签，**抽屉保持展开**，再次点击按钮才收起。
- 列表旁是一列**自下而上的分支图**：主会话为主轴，各 Agent 子会话以细贝塞尔曲线分出，**长度与该 Agent 负责的消息数成比例**；悬浮显示 Agent 名称与消息区间（如"Codex · 51–150（100 条）"）。
- 一眼看出一个主会话的各个阶段分别由哪个 Agent 完成。

### 5. 对话执行

- 多标签并行会话，草稿保留，消息 FIFO 排队，流式输出与工具调用卡片，可随时停止。
- 失败时保留原始请求，正式执行后断流不会重复执行操作。

### 6. MCP 工程工具集

Codial 内置本机 MCP 服务，Agent 读取的是真实工程事实，不靠猜：

| 类别 | 工具（节选） |
|---|---|
| 工程事实 | `codial_facts`、`codial_unit_digest`、`codial_source_excerpt`、`codial_change_summary` |
| 增量状态 | `codial_sync_state`、`codial_layer_status`、`codial_classify_queue` |
| 分类复核 | `codial_classify_units` |
| 业务模块规划 | `codial_module_plan_context`、`codial_module_plan_propose`、`codial_module_plan_apply`、`codial_module_plan_cleanup` |
| Spec | `codial_spec_targets`、`codial_spec_create`、`codial_spec_get`、`codial_spec_update`、`codial_spec_context` |
| 状态文档 | `codial_note_sync_state`、`codial_note_save` |
| 会话交接 | `codial_chat_context`、`codial_chat_history`、`codial_chat_sync_complete` |

### 7. 斜杠指令与 Tool Chip

输入框行首输入 `/` 唤起两级菜单，选中后以可视化胶囊（Tool Chip）挂载到输入框，同时透传 Agent 原生斜杠命令（如 `/compact`）。

| 指令 | 作用 |
|---|---|
| `/codial` → 工作台 / 工程 | 增量同步：复核分类 → 归纳业务模块与清理陈旧链路 → 同步缺失或过期的节点状态文档 |
| `/spec-create` | 基于真实节点创建结构化 Spec 草稿 |
| `/spec-update` | 修订已有 Spec 的需求或开发文档 |
| `/spec-run` | 按任务清单实施修改、运行测试，回写进度 |
| `/ui-design` | 把 UI 设计模式中的修改快照发给 Agent 落回源码 |

菜单上显示待处理数量提示，例如有分类待复核时直接标出。

## 典型流程

1. 设置页安装并登录一个 Agent，新建对话，选择模型与权限。
2. 输入 `/codial` 整理工程，或输入 `/spec-create` 开始一次需求。
3. 中途切换到另一个 Agent 继续，Codial 自动交接上下文。
4. 在会话历史分支图中回看每段由哪个 Agent 完成。

## 可以宣传的点

- "11 种编码 Agent，一个工作台托管安装、统一对话。"
- "同一个会话里从 Gemini 换到 Codex 再换回来，上下文自动交接。"
- "一张分支图，看清这次开发每一段是哪个 Agent 干的。"
- "Agent 通过 MCP 读取真实代码事实，不再盲猜项目结构。"

## 表述边界

| 可以说 | 避免说 |
|---|---|
| 接入多种 ACP Agent，可尝试复用本地认证 | 任意账号免登录，模型、工具和历史全部互通 |
| 切换 Agent 时自动交接历史上下文 | 不同 Agent 的原生记忆完全一致 |
| 托管程序以本机用户权限运行 | 所有数据永远不出本机（外部 Agent 与模型会传输上下文） |

## 实现依据

[ACP 运行时](../../server/modules/agent/src/acp/runtime.rs) · [托管安装](../../server/modules/agent/src/managed/agent_install.rs) · [Agent 发现](../../server/modules/agent/src/managed/discover.rs) · [历史交接](../../server/modules/agent/src/managed/chat_sync.rs) · [MCP 工具](../../server/app/src/mcp/schema.rs) · [指令模板](../../server/app/src/workflows/actions.rs) · [斜杠菜单](../../clients/desktop/src/ui/app/agent/slash.rs) · [会话分支图](../../clients/desktop/src/ui/app/agent/management.rs) · [Agent 设置](../../clients/desktop/src/ui/app/agent/settings.rs) · 开发文档：[Agent](../agent/README.md)
