# 客户端

[文档导航](../README.md) · [本机服务端](../server/Rust服务端.md)

| 入口 | 工作目录与命令 | 用途 |
|---|---|---|
| [桌面端](../../clients/desktop) | `clients/desktop` 中运行 `cargo run` | GPUI 工作区、关系画布、Agent、Spec 与状态文档 |
| [Web](../../clients/web) | 首次在 `clients` 运行 `npm ci`，再在 `clients/web` 运行 `npm run dev:ui` | 连接已启动的 Rust 服务端，默认 Vite 端口 5199 |
| [SDK](../../clients/sdk) | `clients` 中运行 `npm run typecheck` | HTTP 客户端及类型。`classifyQueuePage` 读取单页，`classifyQueue` 返回完整列表 |

桌面端通过 `CODIAL_SERVER_URL` 指定服务地址，默认连接 `http://127.0.0.1:3780`。使用自行编译的服务端时，先在 `server` 运行 `cargo run -- serve`。更改桌面 UI 无需重新编译服务端。

- [桌面布局与操作](./桌面客户端规范.md)介绍工程树、节点详情、独立对话、分屏和调试。
- [画布规范](./画布设计规范.md)说明主链、挂载位置、方法深度和高亮。
- [UI 设计与单组件预览](../ui/README.md)介绍工作台设计模式、原生 WebView2 设计 Pane 与单组件实时调试。
- [Spec 协作](../spec/Spec关联协作.md)区分底部文档、右侧状态文档和会话。
- [打包与协议同步](../publishing.md)说明 Web 如何携带 Rust 产物。
