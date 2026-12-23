# UI 设计与单组件预览

[文档导航](../README.md) · [工程架构](../ARCHITECTURE.md) · [桌面客户端](../client/README.md) · [服务端模块](../server/README.md)

UI 设计模块（`codial-ui`）提供工作台「设计模式」、单组件实时交互沙箱、Props 自动推断与持久化，以及 Agent 协同改版能力。

## 1. 桌面端交互方式（工作台设计模式）

1. 在项目工作台的**任意工程泳道**上右键选择 **「✦ 进入设计模式」**（或点击泳道列头右侧 **「✦ 设计」**），不限制前后端工程（兼容混有 `.jsp` / `.html` / `.ftl` / `.vue` / `.tsx` 等界面的工程）。
2. 进入设计模式后自动调整布局：
   - 左侧资源管理器自动折叠（退出时还原）；
   - 工作台画布聚焦为当前选中工程的单一泳道，作为业务模块导航列；
   - 右侧打开宽敞的 **「设计模式」Pane**（`TabKind::Design`，默认占主区约 70% 宽度，支持拖拽调宽）。
3. 点击左侧工程泳道中的任意业务模块，设计 Pane 自动联动：
   - **上方主画布**：通过原生系统 WebView（Windows Edge WebView2 / macOS WKWebView，基于 `wry`）直接加载虚拟 Vite 单组件沙箱，支持点击、表单输入、表格滚动、Vite HMR 实时热更新，并支持内置 **DevTools** 调试与弹窗自动避让；
   - **下方一行组件切换条**：横向列出当前模块关联的全部 UI 组件或模板文件，点击即可毫秒级切换上方预览；
   - **顶栏工具**：支持 **⚙ Props**（自动预填推断出的组件 Props，支持保存覆盖与恢复默认）、**Desktop / Mobile (390px)** 视口切换、**↻ 刷新**、**DevTools**、**浏览器打开 ↗**、**✦ Agent 设计**、**退出设计**。
4. 节点详情（Inspector）保持纯粹，不再塞入缩略预览图。

## 2. 服务端架构（`server/modules/ui`）

`codial-ui` 仅依赖 `codial-shared`（可选 `sqlite` feature），包含 4 个核心单元：

| 文件 | 职责 |
|---|---|
| [model.rs](../../server/modules/ui/src/model.rs) | UI 设计节点、版本、画布批注模型（支持原型、外链、截图） |
| [store.rs](../../server/modules/ui/src/store.rs) | `.codial/state.sqlite3` 持久化（`ui_designs`、`ui_design_revisions`、`ui_design_pins`、`ui_component_props`） |
| [sandbox.rs](../../server/modules/ui/src/sandbox.rs) | 虚拟 Vite 单组件沙箱（零入侵源码、按需启停、自动注册 Element Plus / Icons / AntD / NaiveUI / Pinia / Vue Router 内存路由、Vue/React Props 自动推断、终端错误日志回传、可选 Headless 截图） |
| [preview.rs](../../server/modules/ui/src/preview.rs) | 独立交互原型预览与画布打点批注页（`/api/ui/designs/{id}/preview`） |

## 3. HTTP 与 MCP 接口

- **单组件实时沙箱与 Props**：
  - `POST /api/ui/preview/component`：按工程按需启动/复用虚拟 Vite 沙箱并返回组件预览 URL；
  - `POST /api/ui/preview/component/screenshot`：使用本机 Edge/Chrome Headless 生成缓存 PNG；
  - `GET / POST / DELETE /api/ui/preview/component/props`：读取（含静态推断默认值与已保存覆盖）、保存、重置组件自定义 Props；
  - `GET /api/ui/preview/sandboxes`、`POST /api/ui/preview/sandboxes/stop`：查看与回收沙箱子进程。
- **UI 设计稿与批注**：
  - `GET / POST /api/ui/designs`、`GET / PATCH / DELETE /api/ui/designs/{id}`
  - `POST /api/ui/designs/{id}/revisions`、`POST / PATCH / DELETE /api/ui/designs/{id}/pins`
  - `GET /api/ui/designs/{id}/preview`
- **MCP 工具**：`codial_ui_list`、`codial_ui_get`、`codial_ui_save_revision`、`codial_ui_update`。

## 4. 后续多端扩展方向

当前原生沙箱覆盖 **Vite + Vue 3 / React** 工程；服务端模板（如 `.jsp` / `.html` / `.ftl`）与非 Vite 项目可在设计模式中查看列表并交给 Agent 设计或直接改源码。后续扩展 Android（Compose/XML）、iOS（SwiftUI）或 GPUI 预览时，可将 `sandbox.rs` 拆分为统一 `UiPreviewProvider` 扩展点，沿用「设计态原型快速迭代 + 验证态原生渲染」的双态模式。
