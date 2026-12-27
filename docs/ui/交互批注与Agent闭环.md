# 交互批注与 Agent 闭环

[功能总览](README.md) · [沙箱预览与 Props 推断](沙箱预览与Props推断.md) · [预览与版本速查](预览与版本.md)

本篇追踪桌面端原生 WebView 如何嵌入组件舞台、采集用户的视觉交互（拾取/批注/改文案），并通过修改快照与 `/ui-design` 指令形成“所见即所得 → Agent 精准改源码”的闭环。

[桌面设计面板](../../clients/desktop/src/ui/app/ui_design.rs) 管理多选工程画布目录、视口尺寸与快照队列；[原生 WebView 封装](../../clients/desktop/src/ui/webview.rs) 负责 Windows WebView2 / macOS WKWebView 托管与重入保护；[模型与存储](../../server/modules/ui/src/model.rs)、[store.rs](../../server/modules/ui/src/store.rs) 持久化设计稿与版本。

## 1. 原生 WebView 嵌入与视口控制

- **自适应视口与拖拽调尺**：设计舞台提供 Desktop / Mobile 快捷切换，并支持直接拖拽渲染画布边缘调整宽高；当外层 Pane 缩小时，渲染区域自动跟随容器边界缩放，不会溢出遮挡右侧 Agent 面板。
- **焦点与事件隔离**：在右侧 Agent 输入框聚焦打字时，键盘输入归属 GPUI 面板，不会穿透进入 WebView 内的表单组件。
- **初始化重入保护**：WebView2 初始化期间通过 `WebViewBusyGuard` 防止同步回调重入导致 GPUI `RefCell already borrowed` 崩溃。

## 2. 右键三合一交互与修改快照

在预览舞台中，沙箱注入脚本把前端 DOM 交互回传给桌面端：

| 交互动作 | 采集内容 | 用途 |
|---|---|---|
| **元素拾取（定位源码）** | DOM 选择器、边界盒与对应源码文件路径/行号 | 精准定位要修改的组件源码位置 |
| **画面批注打点** | 画面坐标 `(x, y)`、目标元素上下文与用户修改意见 | 记录布局、样式或交互需求 |
| **直接修改文案** | 原始文本、修改后文本与目标元素定位 | 所见即所得改文案并生成明确 diff |
| **按住 `Alt` 悬停** | 元素尺寸与相对间距 | 辅助视觉走查 |

上述采集结果按组件聚合为**修改快照**（可勾选要执行的条目，支持撤回/清空），与实际源码修改解耦：用户确认无误后点击「快照发给 Agent」，或在右侧 Agent 输入框输入 `/ui-design` 挂载快照胶囊（`attach_ui_design_chip`），在当前会话中直接下发给 Agent 修改业务源码。

## 3. 原型设计稿与多版本管理

除真实组件预览外，[model.rs](../../server/modules/ui/src/model.rs) 与 [store.rs](../../server/modules/ui/src/store.rs) 还支持独立原型设计稿（`UiDesignSummary`）：

- **类型与来源**：支持 `Page` / `Component` 两种形态，以及 `Prototype`（HTML/CSS 原型）、`ExternalLink`（Figma/墨刀等外链）和 `Image`（设计图）三种来源。
- **状态流转**：`Draft` → `Approved` → `Synced`，支持关联 `project_id`、`target_unit_id` 和 `spec_id`。
- **版本与批注**：通过 `revisions` 保存历史修订，通过 `pins` 追踪待处理/已解决批注数，通过 [preview.rs](../../server/modules/ui/src/preview.rs) 渲染独立预览页；Agent 可通过 `codial_ui_list`、`codial_ui_get`、`codial_ui_save_revision`、`codial_ui_update` 读写原型稿。

## 4. 回归观察点

- 验证缩小设计面板宽度时，WebView 渲染区域跟随收缩，不覆盖右侧 Agent 区域。
- 验证沙箱加载中点击组件列表下方条目时，不触发 WebView2 `RefCell` 重入 panic。
- 验证在 Agent 输入框输入内容时，按键不会落入 WebView 内嵌页面。
- 在 `server` 目录执行 `cargo test --locked -p codial-ui --test ui_behavior -- --test-threads=1`。
