# Rust 服务端

[文档导航](../README.md) · [工程架构](../ARCHITECTURE.md)

从仓库根目录进入 `server`，运行 `cargo run -- serve`。默认连接地址是 `http://127.0.0.1:3780`。首次使用可在桌面端选择工作区，命令行操作建议显式指定 `--root`。

| 任务 | 阅读入口 |
|---|---|
| 编译、调试、管理工程、调用 HTTP | [Rust 服务端](./Rust服务端.md) |
| 查找代码与验证改动 | [模块职责](#开发定位) · [运行路径](#运行路径) · [交付检查](#交付检查) |
| 文件扫描、缓存和增量复扫 | [模块边界与回归验收](../classification/模块边界与回归验收.md) |
| 对接 MCP 或 ACP | [Agent 协作](../agent/静态分析与Agent协作规范.md) · [协议与接口](../agent/协议与接口设计.md) |
| 查看 Spec 与知识存储 | [文档接口与版本](../spec/Spec驱动开发落地方案.md) |
| 更新 SDK 或分发二进制 | [构建与发布](../publishing.md) |

## 开发定位

| 包 | 代码入口 | 负责事项 |
|---|---|---|
| codial-shared | [shared](../../server/shared/src) | ID、Scope、版本、错误、文件工具、可选 SQLite |
| codial-found | [found](../../server/modules/found/src) | 工作区配置、工程登记、路径、全局索引 |
| codial-engine | [engine](../../server/modules/classifier/engine/src) | L0 源码事实、L1 静态分类、L2 调用链，独立测试 |
| codial-classifier | [classifier](../../server/modules/classifier/src) | 快照和复核、有效视图、模块、跨工程关系、业务域 |
| codial-agent | [agent](../../server/modules/agent/src) | managed 管理安装、认证和能力，acp 管理进程和协议 |
| codial-spec | [spec](../../server/modules/spec/src) | explorer 管理变更文档、关联和版本，knowledge 管理节点文档 |
| codial-ui | [ui](../../server/modules/ui/src) | UI 设计稿与批注存储、虚拟 Vite 单组件沙箱、Props 自动推断与持久化 |
| codial-app | [app](../../server/app/src) | 进程装配、HTTP、MCP、CLI 和跨模块用例，生成 codial |

五个业务模块直接依赖 shared，classifier 额外依赖 engine。引擎只依赖 shared 的非数据库能力。业务模块间的转换由 app 完成。新增依赖要通过仓库根目录的 `node tooling/scripts/check-server-boundaries.mjs --strict`。

## 运行路径

- 工程导入由 [projects.rs](../../server/app/src/workflows/projects.rs) 创建候选配置，先扫描，再在一个 SQLite 写事务中核对原配置、登记工程并提交静态快照。仅登记和新建空目录保留独立操作。测试通过触发器模拟快照写入失败，检查登记回滚、重试和旧配置冲突。
- 分类复核由 [decisions.rs](../../server/modules/classifier/src/review/decisions.rs) 验证证据、指纹和人工锁并生成变更。App 负责加载、副作用和持久化。静态快照与复核后的视图分开。
- 模块规划、工作台投影、归属追踪和业务域规则集中在 [workbench](../../server/modules/classifier/src/workbench)。线上投影与分类库测试使用同一个 project_workbench。
- 桌面 HTTP、MCP 与内嵌 ACP 的 Spec 访问经过 [spec_bridge.rs](../../server/app/src/workflows/spec_bridge.rs)。工具权限和请求解析在入口处理，存储留在 spec。测试覆盖 MCP 创建草稿后从工作台用例读取列表和历史。

## 工作区数据

新建工作区使用 `.codial/state.sqlite3`。实际运行路径下 workspace_config 存配置，analysis_rows 等表保存静态快照，review_state 等表保存复核，spec_revisions、spec_links、spec_proposals 和 spec_pending 保存 Spec 及镜像恢复状态，knowledge 保存节点文档信息，ui_designs、ui_design_revisions、ui_design_pins 和 ui_component_props 保存 UI 设计与组件自定义 Props。共用数据库时不能以文件存在推断某个模块已初始化。只读查询必须检查其表，不能顺手建表。

会话摘要、消息和工具记录写入 `agent_chats`。工作区注册表、托管安装及桌面偏好保存在用户级目录。参见[打开工作区](Rust服务端.md#工作区选择)和[数据备份](../spec/工作区开发记录与跨设备迁移设计.md)。

## 交付检查

日常变更在 `server` 内按模块运行 `cargo test --locked -p <包名>`，包名见[开发定位](#开发定位)。涉及 HTTP、工作区切换或 ACP 协作时执行 `cargo test --locked -p codial-app --bin codial`。其中本地 ACP 测试使用 Node.js 模拟进程。桌面交互另在 `clients/desktop` 执行 `cargo test --locked`。

完整回归在 `server` 目录执行以下命令。四工程只读扫描使用临时工作区，参考目录下需要 backend、frontend、quantor 和 collector。

```powershell
cargo fmt --all -- --check
cargo check --locked --workspace --tests
cargo test --locked --workspace
$env:CODIAL_REFERENCE_ROOT = 'D:\codes\version2\Attribution_Analysis'
cargo test --locked -p codial-app --test runtime_import -- --include-ignored --nocapture
```

四工程基线捕获与对照另见分类回归。数字变化时先核实源工程版本，禁止重录基线掩盖差异。

## 业务边界与回归

| 操作 | 实现与验收 |
|---|---|
| 工作区登记 | [registration](../../server/modules/found/src/registration.rs) 校验旧配置后更新。删除的工程 ID 保留在 retiredProjectIds，重导同名工程生成新 ID，显式复用旧 ID 返回错误。 |
| 分析 | [scans](../../server/modules/classifier/src/scans.rs) 按工程调度、恢复缓存、合并静态事实。App 提供工作区配置和路径，并协调提交。 |
| 移除工程 | 配置、复核记录和工程快照在同一写事务清理，源目录保留。历史 Spec 按当前目标动态返回 invalidScopes，不修改原始版本。 |
| Spec | [真实工作流回归](../../server/app/tests/workflows_e2e.rs) 覆盖扫描、损坏缓存重建、冲突、任务进度、验收、文档提案拒绝、重新登记和失效关联。 |
| 文档复核 | 需求文档和节点文档共用 [Markdown 文件工具](../../server/modules/spec/src/markdown.rs)。采纳和拒绝必须携带当前 proposalId，采纳还检查事实摘要和文件摘要。拒绝不撤销已验收 Spec。 |
| Agent | [会话操作](../../server/modules/agent/src/managed/acp_chats.rs) 和 AgentService 共用 [SQLite 存储](../../server/modules/agent/src/storage.rs)。任务登录字段统一为 methodId。模拟子进程测试不代表第三方账号已通过在线验证。 |

## 新增功能的约束

业务模块不得导入同级模块，也不要另建仅供测试使用的服务层。跨模块操作放在 app/src/workflows。HTTP、MCP 和 CLI 使用模块公开入口，禁止直接打开数据库或操作文档存储。对行为的变更同时补充模块级测试与可由客户端触发的端到端用例。

SQLite 保证库内事务原子性。Markdown 文件和进程启动不在这一事务内。Spec 文档通过 spec_pending 恢复中断写入，常驻文档检测外部修改后停止覆盖。跨设备复制应先停止写入进程。
