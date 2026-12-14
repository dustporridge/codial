# Rust 服务端

目标是由一个 Codial 进程提供本地 HTTP、CLI 和 MCP 能力。Web 保持 React + TypeScript。原生版已在 Windows x64 MSVC 完成编译和发行包基础联调。完整分类与链路仍需对照，日常发行入口暂时使用兼容版。

## 代码边界

| 位置 | 职责 |
| --- | --- |
| `server/Cargo.toml` | Cargo Workspace，默认构建 application |
| `server/application/rust/main.rs` | CLI 参数和进程入口 |
| `server/application/rust/projects.rs` | 工程注册、移除和工作区配置保存 |
| `server/application/rust/workspace.rs` | 工作区配置、读取旧库、写入原生快照 |
| `server/application/rust/http.rs` | HTTP、静态文件、SSE、扫描并发控制 |
| `server/application/rust/relations.rs` | 画布类级关系投影 |
| `server/application/rust/mcp.rs` | stdio 只读工具 |
| `server/engine/src/lib.rs`、`scan.rs` | 引擎库及 Java、Vue 扫描规则 |
| `server/application/src/api` | 当前 Web 使用的 TS 契约和浏览器 SDK |
| `tests/native/server.test.mjs` | 运行发行二进制，通过实际 SDK、CLI 和 MCP 验证同一工作区 |

原生服务以 Rust 函数直接调用引擎。引擎不打开数据库，不启动 HTTP，也不依赖 Application。原有 `server/engine/src/main.rs` 仅为 TS 兼容模式保留。原生版不会启动它。后续应将 HTTP 请求与返回值逐项改为强类型 DTO，并从应用契约生成客户端类型。

## 构建和验证

Windows 使用 x64 MSVC Rust 工具链、C++ 编译工具和 Windows SDK。SQLite 由 rusqlite bundled 编译。首次构建需要下载依赖。根目录安装 npm 依赖后执行以下命令。

```powershell
npm run server:verify
```

这条命令运行整个 Cargo 工作区测试，构建 release 版服务和 Web，再使用隔离的临时工作区做端到端验证。没有 Cargo 时直接失败。仅验证浏览器构建可运行 `npm run build:rust:ui -w @dustporridge/codial`。

## 从 Web 目录开发

```powershell
cd clients/web
$env:CODIAL_WORKSPACE = 'D:\workspaces\demo'
npm run dev:rust
```

指定的目录应包含 `codial/workspace.json`。省略 `CODIAL_WORKSPACE` 时，优先使用仓库根目录下已有的工作区，否则自动初始化 `.codial-home/native-dev` 作为独立开发工作区。运行 `npm run dev:rust -- --check` 可以启动服务，检查 Vite 代理，再自动退出。浏览器使用 Vite HMR，Rust 修改后需要重新运行。设置 `CODIAL_PORT` 和 `CODIAL_WEB_PORT` 可以切换默认端口 3780 和 5199。只查看原库时使用 `npm run dev:rust -- --original`。

要创建独立验证工作区，在仓库根目录执行以下示例。替换路径为本地实际目录。可以重复指定 `--project`，已有 workspace.json 时 init 会拒绝覆盖。

```powershell
npm run server:build
$exe = '.\server\target\debug\codial.exe'
& $exe init --root D:\workspaces\demo --project D:\src\orders --project D:\src\orders-ui
& $exe scan --root D:\workspaces\demo
& $exe status --root D:\workspaces\demo
```

独立交付预览包时在 `clients/web` 执行以下命令。运行时不依赖 Node.js。

```powershell
npm run build:rust
.\dist-rust\codial.exe serve --root D:\workspaces\demo --static .\dist-rust\web
```

## 工程管理

原生版 Web 点击工程旁的加号可直接粘贴路径。HTTP 对应 `GET /api/projects`、`POST /api/projects` 和 `POST /api/projects/remove`。CLI 和 HTTP 共用配置写入逻辑。相对输入路径按服务进程的工作目录解析，推荐传绝对路径。

```powershell
& $exe project list --root D:\workspaces\demo
& $exe project add D:\src\billing --id billing --stacks java --root D:\workspaces\demo
& $exe project remove billing --root D:\workspaces\demo
```

未指定技术栈时检测 Java 和 Vue。添加后需要扫描才能看到新工程的分析结果。移除只取消工程注册，保留源目录。工程变更会写入和兼容版共用的 `codial/workspace.json`，写入前检查外部改动，保留无关配置。请避免两个进程同时修改同一工作区。`--original` 禁止通过 HTTP 修改工程和扫描。

## 迁移边界

- 工作区由启动参数固定。每次启动读取配置。扫描通过 `POST /api/scan` 接受空对象，暂不接受选定工程、规则组合及增量扫描。并发扫描返回 409。
- 没有原生快照时只读打开 `codial/codial.db`，优先读取 v4 facts_json 和 links_json，缺少快照时使用分层表。原生扫描成功后将新结果提交至 `codial/rust-preview.db`。后续原生启动优先使用该快照。`serve --original` 忽略预览快照并禁用扫描。原库和预览库不自动同步。
- 当前原生扫描基于文件名、目录、注解和文本模式，按工程内唯一符号建立候选边，重复符号不自动连接。只支持 java 和 vue。尚未覆盖自定义扫描根、排除规则、精确方法调用、完整框架增强和 Agent 覆写。不得用预览结果覆盖原有工作区成果。
- HTTP 可查询工作区、工程、状态、基础单元、详情、入口、关系图、类级链路和原库中的模块与表。SSE 通知本进程内的扫描完成和工程变更。MCP 仅开放 status、facts、units、links、entries、chains、tables、modules 八个读取工具。
- 原生版尚缺多工作区切换、完整 L2/L3 计算、分类提案和复核、知识文档、数据库连接等能力。ACP 仍在规划中。

## 切换默认入口前

1. 复用 `server/Cargo.lock` 在其他平台验证原生构建和 SDK 联调。
2. 对照同一批 Java 和 Vue 样例的单元、角色证据、方法边、链路顺序和旧库读取结果。
3. 按应用操作注册表补齐 HTTP、CLI 和 MCP，验证项目设置、人工覆写以及撤回记录可以无损迁移。
4. 测量冷扫描、增量扫描和多工程峰值内存。验证各发行平台后再切换 npm 默认构建与发布入口。
