# Codial

Codial 在本机索引工程中的类型、组件、函数和方法，帮助用户查看引用关系、追踪调用链并定位源码。静态分析提供基础分类、功能链路和跨工程契约。用户可通过 ACP 接入 Agent，基于同一份证据复核职责、规划工程内业务模块和跨工程业务域。

当前主力客户端为纯 Rust GPU 加速桌面端（[clients/desktop](clients/desktop)，基于 GPUI 0.3），与 [clients/web](clients/web) 共用独立的本机 Rust 服务端（[server](server)）。完整现状与目录导航见 **[文档总览](docs/README.md)**，分析验证要求见 [源码事实与分析验收](docs/classifier/分析验收.md)。

## 本地开发

### 1. 启动 Rust 服务端

需要 Rust 与本机 C/C++ 工具链（Windows MSVC 需要 Visual Studio Build Tools 的 C++ 桌面开发组件与 Windows SDK）。

```powershell
cd server
cargo run -- serve
```

默认监听 `http://127.0.0.1:3780`，读取最近使用的工作区（没有可用工作区时等待用户选择目录；指定仓库开发工作区可加 `--root ../.codial-home/native-dev`）。

### 2. 启动 GPUI 桌面客户端（推荐）

另开终端执行：

```powershell
cd clients/desktop
cargo run
```

也可在未启动服务端时直接打开桌面端，点击顶栏「启动本机服务端」拉起本机 `codial` 服务端。详见 [Codial Desktop 说明](clients/desktop/README.md) 与 [桌面客户端规范](docs/client/README.md)。

### 3. 启动 Web 客户端（可选）

使用 Node.js 22.13+，首次在仓库根目录执行 `npm ci`：

```powershell
cd clients/web
npm run dev:ui
```

打开 `http://127.0.0.1:5199`（Vite 将 `/api` 代理到 `127.0.0.1:3780`）。Web 开发和发布步骤见[构建与发布](docs/server/构建与发布.md)。

## 分析与协作

工作区导入工程后，先确认[静态分析与功能链路](docs/classifier/README.md)，再用 [Agent 工具](docs/agent/协议与工具.md)复核分类和规划业务模块。需要执行一次变更时，通过 [Spec](docs/spec/README.md) 关联目标、任务和验收证据。

## 生产构建与打包

```powershell
cd server
cargo build --release --locked
cd ../clients/web
npm pack
```

跨平台分发、离线验证和发布步骤见 [构建与发布](docs/server/构建与发布.md)。

[完整文档与模块索引](docs/README.md)
