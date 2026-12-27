# ACP 接入与运行管理

[功能总览](README.md) · [模型与能力配置](模型与能力配置.md)

本篇追踪一个 Agent 从设置页出现，到可以创建会话，再到卸载的过程。接口路径均相对于 `/api/acp`。

[注册与认证入口](../../server/modules/agent/src/acp/runtime/registry.rs) 负责注册、登录相关操作和握手验证。[运行时](../../server/modules/agent/src/acp/runtime.rs) 保留预热、连接建立、原生恢复和关闭。[关系投影](../../server/modules/agent/src/acp/runtime/relations.rs) 汇总持久绑定与在线状态。

## 1. 设置页展示的几类事实

| 用户看到的信息 | 来源 | 能回答的问题 |
|---|---|---|
| 可托管的 Agent | [agent_install.rs](../../server/modules/agent/src/managed/agent_install.rs) 的 `PACKAGES` | Codial 知道如何安装哪些包 |
| 本机候选 | [discover.rs](../../server/modules/agent/src/managed/discover.rs) 与 `GET /discover` | 托管目录、系统环境或指定可执行路径中能找到什么 |
| 已保存、启用、默认 | [acp_config.rs](../../server/modules/agent/src/managed/acp_config.rs) 的 `acp-agents.json` 与 `GET /agents` | 用户配置了哪个启动命令，默认选谁 |
| 可更新 | [agent_versions.rs](../../server/modules/agent/src/managed/agent_versions.rs) 与 `POST /updates` | 受支持的注册表记录是否提供候选版本 |
| 当前可以连接 | [client.rs](../../server/modules/agent/src/acp/client.rs) 握手、认证及实际发消息 | 进程、账号和所选模型能否分别工作 |

托管清单包括 Antigravity、Codex、Claude Code、Gemini、OpenCode、Copilot、Qwen、CodeBuddy、Kimi、MiniMax 和 Qoder。发现逻辑还会考虑 `CODEX_PATH`、`CLAUDE_CODE_EXECUTABLE` 等环境变量。新增一个发现路径只影响候选来源，安装、认证隔离、恢复原生会话还须分别验证。

## 2. 安装和升级

[设置页](../../clients/desktop/src/ui/app/agent/settings.rs) 通过 [HTTP 路由](../../server/app/src/acp/http.rs) 提交 `POST /agents/{id}/tasks`。[任务实现](../../server/modules/agent/src/acp/tasks.rs) 区分 Install、Verify、Update、ListAuthMethods、Authenticate 和 Uninstall。

1. 按 Agent 检查任务状态。运行、保存、取消中的任务会阻止重复启动。`GET /tasks` 提供快照，`GET /tasks/events` 通过 SSE 推送阶段、进度和日志。`POST /tasks/{id}/cancel` 面向安装等后台任务，聊天停止使用另一套接口。
2. 版本刷新读取公共 ACP Registry。常规刷新使用约 24 小时的 `acp-registry-v1.json` 缓存，下载有超时和体积限制。只采纳受支持包和符合解析规则的三段数字版本。这里的最新版本指注册表可识别的候选，可能滞后于厂商发布。
3. 按包选择安装方式并使用版本目录。核对新命令、保存配置和 `prune_versions` 是不同步骤。正常升级后保留目标版本，磁盘残留需结合任务日志判断。设置页没有把旧版本作为日常切换对象。
4. 注册配置修改与程序卸载分别走 Agent 配置接口和卸载任务。删除默认配置时会优先选择剩余启用项，再回退到剩余首项。

## 3. 登录与进程

`build_sdk_agent` 组装启动命令、工作目录、PATH、代理、认证目录与用户环境配置，通过 stdio 连接 ACP。排查时应对照服务端进程看到的环境。终端里能执行同名命令，仍可能指向另一份安装。

隔离认证由 [auth.rs](../../server/modules/agent/src/managed/auth.rs) 等实现。Codex 使用 `CODEX_HOME`，Claude 使用 `CLAUDE_CONFIG_DIR`，Gemini 涉及 `GEMINI_CLI_HOME` 和用户目录变量。其他适配器还可能使用 XDG 目录。实际读取哪些凭据取决于 CLI。列出认证方式、完成登录、握手成功、模型返回首条回复应分别记录。

会话由 [AcpManager](../../server/modules/agent/src/acp/runtime.rs) 管理。`/sessions/warm` 预热、`/sessions` 创建、`/sessions/load` 加载的复用条件见[会话管理](会话管理.md)。关闭桌面标签、终止运行时连接、删除主会话和卸载程序分别影响不同对象。

## 4. 卸载选项到底清什么

`Job` 的卸载流程取得设置锁，检查命令确属托管版本、解析目录并拒绝仍有活动会话的 Agent。未保存配置时还可以从托管安装记录定位版本。

| 操作 | 保留数据 | 清除数据 |
|---|---|---|
| 已保存设置 | 有配置时先 `retain_settings`，供重装使用 | `clear_retained` 删除保留文件及该 Agent 的隔离认证目录 |
| 程序与注册 | 清理旧版本、卸载目标版本、移除注册和缓存 | 同左 |
| 工作区关系 | 保留 | 对传入的每个工作区调用 [clear_agent](../../server/modules/agent/src/managed/acp_chats.rs) |

`clear_agent` 在单工作区事务内删除该 Agent 的子会话、绑定和同步任务，并清除相关主会话摘要中的原生 ID 和目录字段。**Codial 主会话正文仍保留**，其他 Agent 仍可使用。外部 CLI 自管目录、云端历史和未传入的工作区无法由此保证清空。程序删除先于工作区清理，后者失败时可能出现程序已卸载、关系尚有残留的状态。

## 5. 回归观察点

用临时目录分别验证外部命令拒绝卸载、活跃会话阻止卸载、更新后只有目标版本、保留设置重装、清除数据后另一 Agent 的绑定及主历史仍可读。任务结束后重新读取注册表和工作区关系，避免仅凭进度条判断成功。
