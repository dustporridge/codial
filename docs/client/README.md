# 客户端 · 功能总览与实现分析

[总览](../README.md) · [布局与源码阅读](布局与源码阅读.md) · [画布与节点交互](画布与交互.md) · [主题、国际化与 Sidecar 运行](主题国际化与Sidecar运行.md) · [构建与发布](../server/构建与发布.md)

桌面端使用纯 Rust 和 GPUI 0.3，Web 端使用 TypeScript。两者访问同一本机 Rust 服务（默认 `127.0.0.1:3780`），桌面端支持自动以 Sidecar 方式拉起并托管本机服务端。

## 现状地图

| 专题 | 文档 | 覆盖内容 |
|---|---|---|
| 01 布局与源码阅读 | [布局与源码阅读](布局与源码阅读.md) | 三栏分屏、固定画布首标签、Code View 源码目录与只读阅读器、模式切换过渡 |
| 02 画布与节点交互 | [画布与节点交互](画布与交互.md) | 画布右上角工具条、原位高亮、三档完整度记忆与跨工程连线原则 |
| 03 主题、i18n 与打包运行 | [主题、国际化与 Sidecar 运行](主题国际化与Sidecar运行.md) | L0–L3 日夜主题色阶、Fluent 国际化、嵌入式 Sidecar 生命周期与便携打包 |

## 快速启动与开发命令

| 任务 | 目录 | 操作 |
|---|---|---|
| 启动服务 | `server` | `cargo run -- serve` |
| 启动桌面 | `clients/desktop` | `cargo run` |
| 首次安装 Web 和 SDK 依赖 | `clients` | 使用 Node.js 22.13 或更高版本执行 `npm ci` |
| 已有服务时启动 Web | `clients/web` | `npm run dev:ui`，访问 `http://127.0.0.1:5199` |
| 检查类型和协议 | `clients` | `npm run typecheck`、`npm run sdk:check` |

若在 `server` 预先执行过 `cargo build`，也可以在 `clients/web` 用 `npm run dev` 启动已有程序与 Vite。切换服务端口时先设置 Web 终端的 `CODIAL_PORT`。

桌面端从 [main.rs](../../clients/desktop/src/main.rs) 启动，[api](../../clients/desktop/src/api) 处理服务交互，[layout](../../clients/desktop/src/layout) 管理分屏，[ui/app](../../clients/desktop/src/ui/app) 组织工作区与面板。Web 与 SDK 的命令由 [clients/package.json](../../clients/package.json) 统一管理。
