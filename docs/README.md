# Codial 开发指南

面向产品介绍、宣传文案策划与演示录制，请先阅读 **[Codial 功能介绍](功能介绍/README.md)** 与 **[完整功能地图](功能介绍/功能地图.md)**。

Codial 是纯 Rust 原生多工程可视化开发工作台。一个工作区绑定一个根目录和一个项目工作台：左侧工程树支持结构视图与源码视图（Code View）切换，中间画布展示代码结构与跨工程协作，工作台可多选工程进入 **Spec 驱动开发** 或 **UI 设计模式**，右侧常驻多 Agent 对话与工具协作区。

## 第一次运行

开发调试时可分别启动服务端与桌面端，也可直接启动桌面端由内置 Sidecar 逻辑自动拉起本机服务端：

```powershell
cd server
cargo run -- serve
```

```powershell
cd clients/desktop
cargo run
```

默认服务地址为 `http://127.0.0.1:3780`。打开工作区，导入工程并扫描。静态分析、画布浏览、源码阅读与 Spec 管理均可完全离线运行；需要自动复核分类、生成需求草稿或执行代码修改时，再接入 Agent。

## 按任务查阅

| 我想做什么 | 模块概要 | 实现与维护 |
|---|---|---|
| 全面了解产品功能、提炼宣传卖点 | [功能介绍](功能介绍/README.md) | [功能地图](功能介绍/功能地图.md) · [宣传与取材指南](功能介绍/宣传与取材指南.md) · [代码理解与分类](功能介绍/代码理解与分类.md) |
| 新建、导入或恢复工作区 | [Found](found/README.md) | [登记、切换与备份](found/工作区与数据.md) |
| 查清哪段代码实现了功能，新增语言或框架 | [Classifier 设计、使用与维护](classifier/README.md) | [语言与框架扩展](classifier/扩展与缓存.md) · [分析验收](classifier/分析验收.md) |
| 登录 Agent，复核分类，规划模块 | [Agent](agent/README.md) | [ACP 与 MCP 协作](agent/协议与工具.md) |
| 从需求草稿推进到人工验收 | [Spec](spec/README.md) | [文档格式与状态流转](spec/文档与验收.md) |
| 预览工程真实组件，批注改文案发给 Agent | [UI 设计](ui/README.md) | [组件预览、快照与设计稿](ui/预览与版本.md) |
| 修改桌面布局、画布交互、主题与国际化 | [客户端](client/README.md) | [画布与节点交互](client/画布与交互.md) · [中英术语表](i18n-glossary.md) |
| 调试服务、桌面端一键打包、构建发布 | [服务端](server/README.md) | [构建与发布](server/构建与发布.md) |

## 代码如何协作

桌面端（GPUI 0.3）和 Web 通过 HTTP 与 SSE 访问同一 Rust 服务。`app` 连接客户端、CLI 和 MCP，编排五个业务模块（`found`、`classifier`、`agent`、`spec`、`ui`）；`shared` 提供公共类型、错误码、文件和 SQLite 工具。服务端共七个 crate，只生成一个 `codial` 程序。

一次扫描从 Found 读取工程配置，由 Classifier 生成源码事实、语义分类与调用关系。Agent 通过 ACP 对话并调用 MCP 工具提出修正或实施改动。Spec 按真实节点 ID 关联变更，UI 设计模式通过本地 Vite 沙箱预览组件并把批注与修改快照直连 Agent。项目工作台按工程泳道展示各模块与经过契约验证的跨工程关联，并支持按模块或功能链路做多跳上下游聚焦探索。

[仓库入口](../README.md) · [服务端工作区](../server/Cargo.toml) · [客户端](../clients)
