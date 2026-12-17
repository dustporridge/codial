# Codial

Codial 在本机扫描源码，按工程展示代码分类、功能链路和业务模块。Web 与 Agent 共用独立的 Rust 服务端。当前是预览版本，已实现范围和待完成项见[验收记录](docs/dev/Rust重构进度.md)。

## 本地开发

使用 Node.js 22.13 或更高版本。自行构建服务端时还需要 Rust 和本机 C/C++ 工具链。Windows 的 MSVC 目标需要 Visual Studio Build Tools 的 C++ 桌面开发组件与 Windows SDK。

首次在仓库根目录执行一次 `npm ci` 安装客户端依赖。只开发 Rust 服务端时可以跳过这一步。

**终端一** 从仓库根目录启动服务端。Cargo 会按需编译 Debug 程序。

```sh
cd server
cargo run -- serve
```

**终端二** 从仓库根目录启动 Web 界面。

```sh
cd clients/web
npm run dev:ui
```

打开 [Web 工作台](http://127.0.0.1:5199)。Vite 将 `/api` 转发给本机 3780 端口。修改前端可直接热更新。修改 Rust 后在终端一按 Ctrl+C，重新执行 `cargo run -- serve`。

直接启动服务端会读取最近使用的工作区。要和以前的 `npm run dev` 共用仓库内已有的开发工作区，在 `server` 目录执行 `cargo run -- serve --root ../.codial-home/native-dev`。已有本机编译产物时，仍可在 `clients/web` 用 `npm run dev` 同时启动两个进程。

## 让 ACP Agent 规划业务模块

扫描工程后，在 Agent 面板选择「工程」并新建对话。Codial 会将当前工作区的 MCP 服务挂载到 ACP 会话。

- **规划业务模块** 生成草稿并在对话中报告调整。需要确认时，可回复「应用刚才的提案」，或指定提案编号。
- **规划并应用业务模块** 生成并应用本次提案。打开工程目录的「业务模块」查看带 Agent 标记的模块及其功能链路。

手动接入时，先用 `codial_module_plan_context` 传入 `projectId`，按 `nextOffset` 翻页直到返回 null。每页默认 40 条，最多 100 条。结合核心方法、直接入口与直接访问表判断归属。用 `codial_functional_chains` 和 `chainId` 查看完整链路。

向 `codial_module_plan_propose` 提交增量提案。以下示例中的工程、版本和链路 ID 需替换为查询结果。

```json
{
  "projectId": "mall",
  "revision": "<revision>",
  "modules": [{
    "id": "mall-orders",
    "name": "订单管理",
    "summary": "管理订单的创建和取消",
    "rationale": "取消操作直接修改订单表，释放库存属于下游依赖",
    "chainIds": [{"chainId": "<chainId>", "name": "取消订单"}]
  }]
}
```

每个工程保留一份草稿，新提案替换该工程的旧草稿。重新查询上下文可对照每条链路的 `current` 和 `proposed`。调用 `codial_module_plan_apply` 时传入同一 `projectId` 和提交返回的 `proposalId`。应用后，未提交的链路保留原归属。人工确认的归属受保护。若链路或已有归属变化，请重新读取并规划。只读会话只提供查询工具。

## 生产包

```sh
cd server
cargo build --release --locked
cd ../clients/web
npm pack
```

`npm pack` 自动构建 Web、SDK 和类型，校验并携带 `server/target/release` 下的本机 Rust 程序。只改 Web 可以复用原 Release。跨平台分发、离线验证和发布步骤见[构建与发布](docs/publishing.md)。

## 文档

- [设计思路](docs/设计思路.md) · [工程架构](docs/ARCHITECTURE.md) · [Rust 服务端](docs/dev/Rust服务端.md)
- [前端分类](docs/front/README.md) · [后端分类](docs/backend/README.md)
- [构建与发布](docs/publishing.md) · [迁移验收](docs/dev/Rust重构进度.md)

Rust 版从源码重新生成分析库，不导入旧版扫描结果、标注和裁决。原工程文件保留在原处。
