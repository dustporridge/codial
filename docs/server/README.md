# 服务端模块（server）

[文档总览](../README.md) · [整体架构](../ARCHITECTURE.md)

## 模块职责

本模块负责 Codial 的本地后台运行时与核心业务服务（位于 `server/` 独立 Cargo workspace），统一对外提供 CLI、HTTP REST API、SSE 变更推送、stdio MCP 工具服务与 ACP Agent 宿主运行时，管理工作区生命周期、源码扫描缓存与文档存储。

## 核心实现功能

1. **五层 Crate 架构**：由 `codial-domain`（领域模型与复核规则）、`codial-engine`（Tree-sitter 解析、调用图与扫描引擎）、`codial-application`（工作区、工作台、业务域、复核与增量同步用例）、`codial-infra`（SQLite 快照、文件系统、凭据保护、ACP 宿主与安装器）和 `codial-server`（CLI / HTTP / SSE / MCP 入口）组成。
2. **工作区与工程生命周期**：支持多工作区注册、新建、切换（`POST /api/workspace` 接收 `root`）、重命名与移除；工程移除时确定性级联清理 L0/L1/L3/L5 数据，启动或切换工作区时自动执行孤儿引用自愈（`heal_orphans`）与解析器版本升级重扫。
3. **增量监听与变更影响摘要**：可写服务启动后每 1.5 秒巡检工程源码与 `.codial/` 文档，防抖定向重扫并生成结构化影响摘要（`codial/last-impact.json`），通过 SSE 实时通知客户端刷新。
4. **多工作台与业务域接口**：提供 `/api/facts`、`/api/workbench`、`/api/workbenches`、`/api/business-domains/*`、`/api/sync-state` 等版本化并发安全接口，并支持 `codial openapi` 导出协议。
5. **Spec / 知识存储与数据库元数据**：提供 `/api/specs`、`/api/specs/link`、`/api/knowledge` 接口；支持通过只读 SQLite 连接与 `tbls` 提取外部数据库元数据（Windows 下敏感连接串使用 DPAPI 保护）。
6. **ACP 宿主与 MCP 服务**：管理 ACP Agent 托管安装、会话预热、能力与原生 `/` 命令缓存（`acp-capabilities.json`）、斜杠命令原样透传，以及按 Profile 裁剪的 stdio MCP 服务。

## 模块文档索引

| 文档 | 说明 |
|---|---|
| [Rust 服务端](./Rust服务端.md) | 源码编译运行、CLI 工作区练习、项目工作台与分析接口、增量监听、数据库元数据与开发入口 |
