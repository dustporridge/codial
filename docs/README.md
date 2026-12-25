# Codial 开发指南

面向产品介绍、演示录制和 Muse 宣传策划，先读 [Codial 功能介绍](功能介绍/README.md)。

Codial 在本机分析多个工程。一个工作区绑定一个根目录和一个项目工作台。工程树展示代码结构，工作台展示跨工程协作，Spec 记录一次变更的目标、任务和验收。

## 第一次运行

从仓库根目录打开两个终端，分别启动服务端和桌面端。

```powershell
cd server
cargo run -- serve
```

```powershell
cd clients/desktop
cargo run
```

默认服务地址为 `http://127.0.0.1:3780`。打开工作区，导入工程并扫描。先在工程树选一个类检查方法与调用，再从项目工作台查看模块和业务域。静态分析可以离线运行。需要自动复核或生成需求草稿时，再接入 Agent。

## 按任务查阅

| 我想做什么 | 模块概要 | 实现与维护 |
|---|---|---|
| 新建、导入或恢复工作区 | [Found](found/README.md) | [登记、切换与备份](found/工作区与数据.md) |
| 查清哪段代码实现了功能，新增语言或框架 | [Classifier 设计、使用与维护](classifier/README.md) | [语言与框架扩展](classifier/扩展与缓存.md) · [分析验收](classifier/分析验收.md) |
| 登录 Agent，复核分类，规划模块 | [Agent](agent/README.md) | [ACP 与 MCP 协作](agent/协议与工具.md) |
| 从需求草稿推进到人工验收 | [Spec](spec/README.md) | [文档格式与状态流转](spec/文档与验收.md) |
| 预览工程组件，保存设计修订 | [UI 设计](ui/README.md) | [组件预览与设计稿](ui/预览与版本.md) |
| 修改桌面交互或启动 Web | [客户端](client/README.md) | [画布与节点详情](client/画布与交互.md) |
| 调试服务、更新 SDK、构建发布 | [服务端](server/README.md) | [构建与发布](server/构建与发布.md) |

## 代码如何协作

桌面端和 Web 通过 HTTP 与 SSE 访问同一 Rust 服务。`app` 连接客户端、CLI 和 MCP，编排五个业务模块。`shared` 提供公共类型、文件和 SQLite 工具。服务端共七个 crate，只生成一个 `codial` 程序。

一次扫描从 Found 读取工程配置，由 Classifier 生成源码事实、分类与关系。Agent 可以提出修正，复核结果保留独立记录。Spec 按真实节点 ID 关联变更，UI 设计稿可单独修订。业务域成员关系表达协作范围，工程间调用仍须有契约证据。

[仓库入口](../README.md) · [服务端工作区](../server/Cargo.toml) · [客户端](../clients)
