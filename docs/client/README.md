# 客户端 · 桌面与 Web

[总览](../README.md) · [画布与交互](画布与交互.md) · [SDK 和发布](../server/构建与发布.md)

桌面端使用 Rust 和 GPUI，Web 端使用 TypeScript。两者都访问本机服务，启动一种客户端即可。服务端默认监听 `127.0.0.1:3780`。

| 任务 | 目录 | 操作 |
|---|---|---|
| 启动服务 | `server` | `cargo run -- serve` |
| 启动桌面 | `clients/desktop` | `cargo run` |
| 首次安装 Web 和 SDK 依赖 | `clients` | 使用 Node.js 22.13 或更高版本执行 `npm ci` |
| 已有服务时启动 Web | `clients/web` | `npm run dev:ui`，访问 `http://127.0.0.1:5199` |
| 检查类型和协议 | `clients` | `npm run typecheck`、`npm run sdk:check` |

若在 `server` 预先执行过 `cargo build`，也可以在 `clients/web` 用 `npm run dev` 启动已有程序与 Vite。切换服务端口时先设置 Web 终端的 `CODIAL_PORT`。

桌面端从 [main.rs](../../clients/desktop/src/main.rs) 启动，[api](../../clients/desktop/src/api) 处理服务交互，[layout](../../clients/desktop/src/layout) 管理分屏，[ui/app](../../clients/desktop/src/ui/app) 组织工作区与面板。Web 与 SDK 的命令由 [clients/package.json](../../clients/package.json) 统一管理。
