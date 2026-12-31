# Codial 产品中英文术语表（i18n Glossary）

本术语表作为 Codial 桌面端（GPUI）、Web 端、UI 设计沙箱及文档的统一中英文翻译基准。

## 核心架构概念

| 内部标识 | 简体中文 | English | 备注 |
| :--- | :--- | :--- | :--- |
| `workspace` | 工作区 | Workspace | 顶级目录容器 |
| `project` | 工程 | Project | 工作区下的单个代码仓库/子工程 |
| `workbench` | 项目工作台 | Workbench | 跨工程总览画布（工程泳道 + 模块关联图） |
| `business_module` | 工程模块 | Project Modules | 左侧工程树入口及 L3 工程内功能模块 |
| `feature_flow` | 功能链路 | Feature Flow | 模块内调用链 |
| `classification` | 基础分类 | Classification | L1 代码角色分类 |
| `entry` | 入口层 | Entry | 分类角色 |
| `core` | 核心层 | Core | 分类角色 |
| `exit` | 出口层 | Exit | 分类角色 |
| `support` | 支撑层 | Support | 分类角色 |
| `data` | 数据体 | Data Model | 分类角色 |
| `unclassified` | 未分类 | Unclassified | 分类角色 |

## 核心模式与面板

| 概念 | 简体中文 | English |
| :--- | :--- | :--- |
| 左侧目录 | 工程目录 | Explorer |
| 源码视图 | 浏览源码 (Code View) | Code View |
| 节点详情（底部抽屉） | 节点 / 节点详情 | Node | 底部抽屉三标签之一（状态文档 + 精简子画布 + 逐层下钻列表） |
| 状态文档自动更新 | 状态文档自动更新 | Status Docs Auto-Update | 顶栏工作区/工程/模块三层自动更新开关 |
| 设计模式 | UI 设计 | UI Design |
| 规范模式 | Spec | Spec |
| 协作 / 提案 | 采纳提案 | Accept Proposal |
| 画布节点粒度 | 精简 / 标准 / 完善 | Compact / Standard / Detailed |
| 画布边过滤与聚焦 | 同工程 / 仅关联 / 双向 / 上游 / 下游 | Intra-project / Related Only / Both / Upstream / Downstream |

## 不自动翻译的内容边界

- 代码标识符（类名、方法名、变量名、包名）
- 文件路径、路由地址、API URL
- MCP 工具名与协议字段
- 已有的业务模块名与工程名
- 用户编写的 Spec 文档与状态文档
- 历史 Agent 对话内容（模型随用户输入语言自动适配）
- 编译器与第三方工具原始日志
