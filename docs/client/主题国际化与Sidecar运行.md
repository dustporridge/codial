# 主题、国际化与 Sidecar 运行

[功能总览](README.md) · [布局与源码阅读](布局与源码阅读.md) · [构建与发布](../server/构建与发布.md)

本篇说明桌面端自维护的日夜主题色阶、Fluent 国际化体系、嵌入式 Sidecar 服务端拉起机制，以及便携版一键打包流程。

[主题系统](../../clients/desktop/src/foundation/theme.rs) 定义 L0–L3 配色阶梯；[国际化模块](../../clients/desktop/src/foundation/i18n/mod.rs) 与 [locale.rs](../../clients/desktop/src/foundation/i18n/locale.rs) 管理语言检测与持久化；[主入口](../../clients/desktop/src/main.rs) 与 [api/mod.rs](../../clients/desktop/src/api/mod.rs) 负责 Sidecar 生命周期。

## 桌面端 UI 基础设施

[foundation](../../clients/desktop/src/foundation/mod.rs) 管理主题、语言和图标。界面通过 [components.rs](../../clients/desktop/src/ui/components.rs) 组合图标、按钮和文案。保留原有的 `crate::theme`、`crate::i18n` 导入路径和 `tr!` 宏。

### 图标与操作

- 桌面端采用 Lucide Static 0.468.0。原始 SVG 位于 [assets/icons/lucide](../../clients/desktop/assets/icons/lucide)，随 Windows 和 macOS 包分发 [许可证](../../clients/desktop/assets/icons/LICENSE)。
- [manifest.json](../../clients/desktop/assets/icons/manifest.json) 将操作语义映射到文件名。新增图标时按需复制同版本 SVG，在清单里添加名称。多个操作可以共用一张图，如 `Add` 和 `ZoomIn`。
- [build.rs](../../clients/desktop/build.rs) 生成 Rust 枚举、路径和去重后的嵌入资源表。[Assets](../../clients/desktop/src/foundation/icons.rs) 在应用启动时提供给 GPUI。运行时无需网络、图标字体或外部 SVG 目录。
- 普通图标使用 `icon(Icon::Close)`，指定主题色使用 `glyph(Icon::Module, Theme::accent_purple())`，带文案使用 `labeled`。行内、工具栏、主操作默认分别为 14、16、18 个逻辑像素。点击区域由按钮控制。
- 在多个页面复用的操作通过 `UiAction` 关联图标和 `tr!` 文案。纯图标按钮应提供本地化提示。权限、确认、危险决策保留明确文字。翻译资源只存文案。
- 工程树的类、接口、函数使用 `symbol_badge` 保留 C、I、ƒ。连线、泳道、Markdown 正文与历史消息协议由各自模块处理。

### 验证

在 `clients/desktop` 下执行 `cargo test foundation::` 可验证中英文键和变量一致性，并用 GPUI 将每个 SVG 分别渲染为 12、14、16、18、24、32 像素的图像，检查输出是否包含可见像素。发布前还应在两种主题及语言下检查工具栏、窄面板、弹窗与不同系统缩放比例。

## 1. 日夜主题与 L0–L3 视觉层级

桌面端默认启用**夜间主题**，顶栏提供图标按钮一键即时切换日间 / 夜间（无需重启）。[theme.rs](../../clients/desktop/src/foundation/theme.rs) 统一按四级明度层级定义色板：

| 层级 | 对应区域 | 夜间色值 | 日间色值 | 设计意图 |
|---|---|---|---|---|
| **L0 外壳层** | 顶栏、状态栏、左侧工程 Pane、右侧 Agent Pane | `#0e131e` | `#edf1f7` | 外围统一沉稳底色，收束视觉干扰 |
| **L1 核心画布层** | 中间画布、Spec/UI 模式左侧画布目录 | `#151c2c` | `#f7f9fc` | 比外壳亮一阶，突出核心画布区域 |
| **L2 聚焦舞台层** | UI 设计舞台、Spec 舞台、内嵌节点详情、卡片 | `#1c2538` | `#ffffff` | 再亮一阶，体现模式聚焦与层级递进 |
| **L3 交互重点层** | Agent 输入框等核心操作区 | `#1b2436` | `#ffffff` | 在 L0 外壳上形成清晰对比，突出输入焦点 |

## 2. Fluent 国际化（i18n）

桌面端采用编译时内置的 Fluent（`.ftl`）资源体系（[locales/](../../clients/desktop/locales)），按模块拆分翻译文件，并通过 `tr!()` 宏在界面渲染时动态取词：

- **支持语言**：`简体中文 (zh-CN)`、`English (en-US)`、`跟随系统 (system)`，顶栏下拉框切换后立即重绘全界面。
- **系统语言检测与覆盖**：零额外依赖原生检测系统 Locale，并支持环境变量 `CODIAL_LANG` 覆盖；用户选择持久化在 `~/.codial/desktop-locale.json`。
- **翻译边界**：只国际化 Codial 自身界面文案与术语（参见 [中英术语表](../i18n-glossary.md)）；源码符号、文件路径、用户编写的 Spec 与状态文档、历史 Agent 对话保持原始语言，Agent 回复语言由模型跟随用户输入自然适配。

## 3. 嵌入式 Sidecar 服务端与便携打包

为了实现“用户双击桌面端即一键启动，无需手动先跑服务端”，[main.rs](../../clients/desktop/src/main.rs) 采用 Sidecar 自动托管模式：

1. **启动探测与拉起**：桌面端启动时调用 `api::ensure_local_server_running()`，先探测 `127.0.0.1:3780` 是否已有可用服务；若无，则自动拉起同目录下的内置 `codial` 服务端可执行文件并等待就绪。
2. **退出联动回收**：通过 `ManagedServerGuard` 与 GPUI 的 `on_app_quit` / `on_window_closed` 钩子，在最后一个窗口关闭或应用退出时自动调用 `api::shutdown_managed_server()` 终止由本实例拉起的服务端进程（不会误杀用户外部手动启动的服务）。
3. **跨平台便携打包**：
   - Windows：[build-windows.ps1](../../clients/desktop/packaging/build-windows.ps1) 一键编译服务端与桌面端并组装便携目录/压缩包。
   - macOS（含 Apple Silicon ARM64）：[build-macos.sh](../../clients/desktop/packaging/build-macos.sh) 生成 `.app` Bundle 并将服务端放入包内资源目录。

## 4. 回归观察点

- 验证无外部服务端运行时，直接启动桌面端可自动拉起服务并在关闭窗口后不残留后台 `codial` 进程。
- 验证切换日夜主题和中/英/跟随系统后，顶栏、画布、弹窗与 Agent 面板无截断、无遗漏未刷新文本。
- 验证重启桌面端后，`desktop-locale.json` 正确恢复上次选择的语言偏好。
