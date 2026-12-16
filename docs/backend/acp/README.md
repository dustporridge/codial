# ACP 内嵌 Agent 接入设计

[后端设计](../README.md) · [整体架构](../../ARCHITECTURE.md) · [分层 Agent 优化](../../dev/Agent分类修正.md) · [协议与接口设计](./协议与接口设计.md)

## 接入步骤

在 Agent 管理中选择程序。服务端首先查找本机可执行文件，再检查 `CODIAL_HOME/agents/<id>/<version>`。已有配置保持用户指定的命令和参数。新装程序不会改写全局 PATH，移除配置不会卸载程序。

- 内置目录在 `server/infra/src/agent_install.rs`。Antigravity 使用 [ACP 注册表](https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json) 的固定平台快照，通过 curl 下载并校验 SHA-256。其他内置程序通过 npm 安装固定版本，需要本机 Node.js 和 npm。
- 验证时创建临时会话，无工程上下文、MCP 或推理请求。验证成功不代表模型额度和工具访问均已可用。实际对话才注入工作区 MCP。
- 由 Agent 自行复用本机凭据。如果需要认证，选择 Agent 返回的登录方式，在官方页面完成授权。仅提供终端认证的程序需要先在本机 CLI 中完成登录。Codial 不读取桌面应用或 CLI 凭据文件。

Codial 通过 **ACP（Agent Client Protocol）+ MCP（Model Context Protocol）** 组合方式将用户本机的 Coding Agent（如 Codex、Claude Code、Gemini CLI、OpenCode 或自定义 ACP CLI）内嵌到工作台中：

- **ACP 负责会话与控制面**：Codial Rust 服务端作为 **ACP Client**，管理本机 Agent 子进程生命周期、发起会话、流式接收思考/正文/工具进度，并向前端转发权限审批请求。
- **MCP 负责领域能力与数据面**：在每次创建 ACP 会话（`session/new`）时，服务端自动把当前工作区的 `codial mcp` 注入 `mcpServers`，用户无需在外部工具里手工配置 MCP 或切换工作区路径。

> 非侵入原则：静态扫描、工程目录、画布浏览和人工分类复核始终不依赖任何 ACP Agent；ACP 是可选的增强会话层。

## 1. 总体架构与数据流

```text
Web / 桌面端（右侧 Agent Tab + 顶栏 ACP 全局管理弹窗）
       │  HTTP（配置 / 建会话 / 发消息 / 权限应答）
       │  SSE（会话流式更新 + 工作区变更刷新）
       ▼
Codial Rust Server（server/server/src/acp/）
       │  ACP Client（stdio JSON-RPC 2.0）
       ▼
本机 ACP Agent 子进程（codex / claude / gemini / 自定义 CLI）
       │  session/new { mcpServers: [ codial --root <workspace> mcp ] }
       ▼
codial mcp（复用 server/application 全部 L1～L4 用例与人工裁决保护）
       │  写入 analysis.sqlite3 / workspace.json
       └─▶ HTTP 服务端检测快照变更 ─▶ SSE workspace-changed ─▶ 画布实时刷新
```

### 为什么由 Rust 服务端充当 ACP Client？
1. **统一多端复用**：Web、后续桌面端或 IDE 插件只需调用同一套 HTTP + SSE 接口，不需要在浏览器/前端里直接操作子进程。
2. **精准绑定当前工作区**：服务端通过 `std::env::current_exe()` 直接获取当前 `codial` 可执行文件路径，并注入 `--root <current_workspace_root>`，确保 Agent 操作的永远是用户当前打开的工作区。
3. **复用安全边界**：只读启动模式（`serve --read-only`）下自动向 `mcp` 追加 `--read-only`，且所有写操作仍受 `codial-application` 的结构指纹校验和“Agent 不可覆盖人工裁决”规则约束。

## 2. 配置分层与三颗粒度作用域

### 2.1 配置分层（与跨设备迁移设计对齐）
- **本机全局配置（不随工作区同步）**：保存于用户目录 `.codial/acp-agents.json`（受 `CODIAL_HOME` 环境变量隔离）。所有工作区共享同一套本机 Agent 列表、启动命令、环境变量和默认选中项，从 Topbar 全局 ACP 管理弹窗维护。
- **工作区会话状态（按作用域隔离）**：会话按 `(workspaceRoot, scope, targetId)` 组织，在右侧 `Agent` Tab 中切换作用域时保留独立上下文。

### 2.2 三颗粒度使用场景

| 颗粒度 | 作用域标识 | 目标场景 | 自动注入的最小上下文 | 推荐工具集 |
| --- | --- | --- | --- | --- |
| **全工作区** | `workspace` | 跨工程关联编排、排查未匹配/歧义接口、全局架构问答 | 工程清单与画像计数、待消歧契约摘要 | `project_profile`、`contract_matches`、`exit_points`、`domains` |
| **单工程** | `project` | L1 未分类/冲突节点清理、分类修正、L3 工程内模块划分优化 | 锁定 `projectId`、待复核队列计数、现有模块名录 | `classify_queue`、`classify_explain`、`classify_units`、`plan_propose`、`plan_apply` |
| **单业务模块** | `module` | 围绕模块撰写设计文档、Skill、研发标注或基于模块链路做代码创作 | 锁定 `projectId + moduleId`、模块功能链路摘要、关联文件清单与已有文档 | `target_context`、`relations`、`doc_create`、`skill_create`、`annotation_set` |

## 3. Rust 代码模块划分与官方 SDK 选型

直接复用 ACP 官方 Rust SDK **`agent-client-protocol`**（提供标准协议类型、`Client` trait 与 `ClientSideConnection`），避免手写 JSON-RPC 2.0 编解码与协议字段维护。

服务端在 Tokio 任务中运行 ACP 连接，通过命令通道同时处理请求和取消，通过 SSE 推送事件。

保持现有 crate 依赖方向（`server -> application -> engine -> domain`，`server -> infra`），ACP 作为本机进程与会话适配层落在 `server/server` 与 `server/infra`：

```text
server/
├── infra/src/
│   └── acp_config.rs        # .codial/acp-agents.json 原子读写与默认预设
└── server/src/
    ├── acp/
    │   ├── mod.rs           # AcpManager：全局配置加载、活跃会话表（Send+Sync Handle）、生命周期清理
    │   ├── client.rs        # 基于 agent-client-protocol 的 ClientSideConnection + LocalSet Actor
    │   ├── context.rs       # 三颗粒度（workspace/project/module）初始上下文构造与 MCP 注入
    │   └── http.rs          # /api/acp/* HTTP 路由与会话 SSE 流
    ├── http.rs              # 挂载 /api/acp 路由，共享 Arc<Service> 与当前工作区状态
    └── main.rs              # 保持现有 codial mcp 子命令，供 ACP 自动注入
```

### 关键工程约束
- **进程回收**：会话关闭、超时空闲或主进程退出时必须终止对应子进程（Windows 使用 `kill_on_drop(true)`），防止孤儿 Agent 进程残留。
- **stderr 隔离**：ACP 协议走 `stdout`/`stdin` 换行分隔 JSON-RPC；子进程的 `stderr` 单独异步收集为诊断日志，绝不能混入协议解析。
- **权限解耦**：ACP Agent 发起 `session/request_permission` 时，Rust 端挂起一个 `oneshot::Sender` 并通过 SSE 推送给前端；用户点击“允许一次 / 始终允许 / 拒绝”后，HTTP 接口唤醒 `oneshot` 返回 JSON-RPC 响应。
- 所有 ACP 权限请求均需用户确认，不根据工具标题自动授权。

## 4. 分阶段开发与验收顺序

| 阶段 | 交付内容 | 验收标准 |
| --- | --- | --- |
| **M1 · 全局 ACP 配置与握手测试** | `infra/src/acp_config.rs`、`/api/acp/agents` CRUD 与 `test` 接口、Web Topbar ACP 管理弹窗 | 可添加/编辑/删除/设为默认；点击“测试连通性”能拉起真实 ACP CLI 完成 `initialize` 握手并展示协议版本与能力 |
| **M2 · ACP 会话桥接 + 自动注入 MCP** | `server/server/src/acp/{client,protocol,context,http}.rs`、`/api/acp/sessions` 与 SSE 事件流、权限应答接口 | 创建会话自动挂载当前工作区 `codial mcp`；发送 prompt 能流式收到思考/正文/工具调用事件；支持取消与权限审批；Agent 修改分类后左侧画布自动刷新 |
| **M3 · Web 右侧 Agent Tab 对话面板** | 替换右侧 `Agent` Tab 占位，接入流式消息、工具折叠卡片、内联权限审批条、三颗粒度快捷指令 | 可在全工作区 / 单工程 / 单模块三种粒度下发起对话，切换 Tab 不丢失流式状态 |
| **M4 · 体验与性能增强（可选）** | 同进程 Streamable HTTP `/mcp` 端点（替代子进程冷启动）、会话历史持久化、模块级文件写权限细化 | MCP 调用直接命中内存快照；重开工作区可回看历史会话与关联操作记录 |
