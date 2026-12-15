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
