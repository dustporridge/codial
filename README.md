# Codial

**一个按钮，牵动几个工程？**

**Codial** 是面向多工程项目的 **Spec 驱动可视化开发工作台**——把分散在多个仓库里的前端、后端与计算服务放进同一个工作区，先用静态分析看清跨仓库的真实代码链路，再让多个编码 Agent 基于同一份事实按 Spec 改代码、按真实组件改界面，并把每次变更沉淀进项目的长期状态文档。

> 纯 Rust + GPUI 0.3 原生 GPU 加速桌面端，不依赖 Electron；内置本机服务端、原生终端与 WebView，开箱即用。

---

## 为什么选择 Codial

- **项目级，而非单仓库级**：无需合并仓库，工作台按工程泳道直接呈现跨工程契约关联与多跳上下游依赖，每条连线均有真实调用或 HTTP 契约证据。
- **静态事实打底，Agent 只做增量**：静态扫描、画布浏览、源码阅读与 Spec 管理完全离线可用；指纹级增量变更检测只把真正变化的部分交给 Agent 复核，省 Token、不重复劳动。
- **Spec 驱动，变更全程可追溯**：需求（`FR / AC`）→ 任务（`T`）→ 测试（`V`）与真实代码节点绑定，测试全部 `PASS` 自动流转完成，工作区 / 工程 / 模块三层状态文档记录每次 Spec 演进。
- **一个工作台，多 Agent 协作**：通过 ACP 协议统一接入 11 种编码 Agent（Codex、Claude Code、Gemini CLI、Antigravity 等），同一主会话随时切换并自动交接上下文，配合会话分支图与内置 MCP 工程工具集。
- **对着真实组件改 UI**：原生 WebView 直连本地 Vite 沙箱预览 Vue 3 / React 真实组件，右键拾取源码、画面批注、直接改文案，打包修改快照一键发给 Agent 落回源码。

---

## 核心工作流

```mermaid
flowchart LR
    W["多工程工作区<br/>独立仓库零侵入纳管"] --> C["Classifier 代码理解<br/>10 语言 · 35+ 框架 · 增量检测"]
    C --> B["可视化工作台<br/>泳道画布 · Code View · 底部抽屉"]
    C --> S["Spec 驱动开发<br/>需求 → 任务 → 验证"]
    C --> U["UI 设计模式<br/>真实组件预览与批注"]
    S --> A["多 Agent 协作<br/>ACP 切换 · MCP 事实"]
    U --> A
    A -->|"/codial 增量同步"| N["三层状态文档<br/>工作区 · 工程 · 模块"]
```

---

## 核心能力一览

| 模块 | 解决什么问题 | 关键能力 |
|---|---|---|
| **代码理解（Classifier）** | 快速看清"谁调用谁、谁负责什么" | Java / Python / TypeScript / Vue / Go / Rust / C# / Kotlin / Swift / Dart 等 10 种语言与 35+ 框架解析；入口 · 核心 · 出口 · 数据体 · 支撑五类职责；基础分类 → 功能链路 → 业务模块 → 跨工程契约关联图 |
| **工作台与桌面端** | 在一个窗口里完成看、读、改、跑 | 跨工程与单工程统一泳道画布、多跳上下游聚焦；扁平工程树与 Code View 只读源码标签；底部统一抽屉集成 **终端 / Spec / 节点（Node）子画布与状态文档 / UI-D**；日夜双主题与中英双语 |
| **Spec 驱动开发** | 让 Agent 改动可追踪、可验收 | 结构化需求/开发文档与节点关联；未执行 → 执行中 → 已完成 → 已归档四态流转；工作区 / 工程 / 模块三层状态文档自动更新开关 |
| **Agent 协作** | 摆脱多工具割裂与重复解释上下文 | 11 种 ACP Agent 托管安装与认证；主会话 + 子会话无缝切换；`/codial`、`/spec-create`、`/spec-run`、`/ui-design` 等平台斜杠指令 |
| **UI 设计模式** | 不再靠纯文字向 AI 描述界面改动 | Vite + Vue 3 / React 组件沙箱预览；Props 自动推断与场景 Mock；右键拾取 / 批注 / 改文案；修改快照直连 Agent |

## 从源码启动桌面端

安装 Rust 工具链。Windows 还需要 Visual Studio Build Tools 的 C++ 桌面开发组件、Windows SDK 和 WebView2 Runtime。使用 UI 设计模式时需要 Node.js 和前端工程依赖。

在仓库根目录依次执行以下命令，先构建本机服务，再启动桌面端。

```powershell
cargo build --manifest-path server/Cargo.toml --locked
cargo run --manifest-path clients/desktop/Cargo.toml --locked
```

桌面端默认连接 `http://127.0.0.1:3780`。打开工作区，导入本地工程目录并扫描。点击工作台的模块查看相关上下游，在单工程视图中查看方法调用和源码。

## 开发入口

- [桌面端运行与测试](clients/desktop/README.md) · [代码分类与回归](server/modules/classifier/README.md)
- [Windows 打包脚本](clients/desktop/packaging/build-windows.ps1) · [macOS 打包脚本](clients/desktop/packaging/build-macos.sh)
- [实验性 Web 客户端](clients/web/README.md) 与 [SDK](clients/sdk/) 独立维护，桌面端启动无需构建它们。
