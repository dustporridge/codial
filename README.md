# Codial

Codial 在本机索引工程中的类型、组件、函数和方法，帮助用户查看引用关系、追踪调用链并定位源码。静态分析提供基础分类、功能链路和跨工程契约。用户可通过 ACP 接入 Agent，基于同一份证据复核职责、规划工程内业务模块和跨工程业务域。

当前主力客户端为纯 Rust GPU 加速桌面端（[clients/desktop](clients/desktop)，基于 GPUI 0.3），与 [clients/web](clients/web) 共用独立的本机 Rust 服务端（[server](server)）。完整现状与目录导航见 **[文档总览](docs/README.md)**，分析验证要求见 [源码事实与分析验收](docs/classification/源码事实与分析验收.md)。

## 本地开发

### 1. 启动 Rust 服务端

需要 Rust 与本机 C/C++ 工具链（Windows MSVC 需要 Visual Studio Build Tools 的 C++ 桌面开发组件与 Windows SDK）。

```powershell
cd server
cargo run -- serve
```

默认监听 `http://127.0.0.1:3780`，读取最近使用的工作区（首次启动初始化 `~/.codial/default`；指定仓库开发工作区可加 `--root ../.codial-home/native-dev`）。

### 2. 启动 GPUI 桌面客户端（推荐）

另开终端执行：

```powershell
cd clients/desktop
cargo run
```

也可在未启动服务端时直接打开桌面端，点击顶栏「启动本机服务端」拉起本机 `codial-server`。详见 [Codial Desktop 说明](clients/desktop/README.md) 与 [桌面客户端规范](docs/client/桌面客户端规范.md)。

### 3. 启动 Web 客户端（可选）

使用 Node.js 22.13+，首次在仓库根目录执行 `npm ci`：

```powershell
cd clients/web
npm run dev:ui
```

打开 `http://127.0.0.1:5199`（Vite 将 `/api` 代理到 `127.0.0.1:3780`）。注：Web / SDK 部分旧规划路由待同步至最新 `/api/business-domains/*` 接口，详见 [文档总览](docs/README.md#5-已知缺口与下一步)。

## 让 ACP Agent 一键分层规划

在桌面端 **Agent 设置 → ACP 接入** 下载并登录任一受支持的 ACP Agent 后，工程目录提供两处一键入口，自动按任务绑定裁剪后的 MCP Profile（默认不读源码，缺证据时受控调用 `codial_source_excerpt`，并在对话工具栏审计计数）：

- **单工程「✦ 规划」**（工程目录每个工程行右侧，绑定 `project` Profile）：串联完成该工程的 L1 基础分类复核与 L3 业务模块规划，并以 `apply: true` 直接生效（人工锁定项自动受保护）。
- **跨工程「✦ 智能规划」**（工程目录顶部工作台行，绑定 `plan` Profile）：打开全量工作台画布并展开业务域列表，串联完成所有工程的 L1 分类优化、L3 业务模块规划与 L5 跨工程业务域规划并一步应用生效。

手动或外部 MCP 接入时，按需选择 `--profile <plan|project|classify|module|domain|dev|all>` 启动 `codial mcp`：

1. 用 `codial_layer_status` 查看各工程 `l1Pending`、`confirmedModules`、`autoModules` 与解析健康度。
2. 单工程模块规划：分页读取 `codial_module_plan_context`，向 `codial_module_plan_propose` 提交带可校验 `evidence` ID 的增量模块提案（传 `"apply": true` 可一步校验并应用，或随后调用 `codial_module_plan_apply`）。
3. 跨工程业务域规划：各工程完成 L3 归纳后，分页读取 `codial_business_domain_plan_context`，向 `codial_business_domain_plan_propose` 提交跨工程业务域（区分 `role: "core" | "support"`，禁止引用 `auto:*` 自动模块，支持 `"apply": true` 一步生效）。

完整分层契约与读写校验规则见 [分层归纳规范](docs/classification/分层归纳规范.md) 与 [静态分析与 Agent 协作规范](docs/agent/静态分析与Agent协作规范.md)。

## 生产构建与打包

```powershell
cd server
cargo build --release --locked
cd ../clients/web
npm pack
```

跨平台分发、离线验证和发布步骤见 [构建与发布](docs/publishing.md)。

## 文档导航

- **总览与架构**：[文档总览](docs/README.md) · [工程架构](docs/ARCHITECTURE.md) · [构建与发布](docs/publishing.md)
- **Agent（`docs/agent/`）**：[ACP 接入](docs/agent/README.md) · [协议与接口设计](docs/agent/协议与接口设计.md) · [静态分析与 Agent 协作规范](docs/agent/静态分析与Agent协作规范.md) · [Agent 分类修正](docs/agent/Agent分类修正.md)
- **分类体系（`docs/classification/`）**：[分类体系与解耦架构简介](docs/classification/分类体系与解耦架构简介.md) · [源码事实与分析验收](docs/classification/源码事实与分析验收.md) · [分层归纳规范](docs/classification/分层归纳规范.md) · [功能链路与业务模块](docs/classification/功能链路与业务模块.md) · [后端分类规则](docs/classification/rules/backend/README.md) · [前端分类规则](docs/classification/rules/frontend/README.md)
- **Spec 驱动开发（`docs/spec/`）**：[驱动开发与四级关联设计](docs/spec/驱动开发与四级关联设计.md) · [Spec 关联协作](docs/spec/Spec关联协作.md) · [Spec 驱动开发落地方案](docs/spec/Spec驱动开发落地方案.md) · [工作区开发记录与跨设备迁移设计](docs/spec/工作区开发记录与跨设备迁移设计.md)
- **客户端与服务端（`docs/client/` · `docs/server/`）**：[桌面客户端规范](docs/client/桌面客户端规范.md) · [画布设计规范](docs/client/画布设计规范.md) · [Rust 服务端](docs/server/Rust服务端.md)
