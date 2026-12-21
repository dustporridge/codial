# 分类体系与静态分析模块（classification）

[文档总览](../README.md) · [整体架构](../ARCHITECTURE.md)

## 模块职责

本模块负责将多语言工程源码解析为稳定的结构化事实，并逐层归纳为可被人类理解、画布可视化及 Agent 消费的四级业务架构模型，同时支持外挂专家模型对存疑单元进行二次复核。

## 核心实现功能

1. **L0 源码事实提取**：基于 Tree-sitter 解析 Java / TypeScript / TSX / Vue / Python，产出代码单元（`CodeUnit`）、方法摘要（`doc/span/size/throws/literals/calls[].resolution`）、声明与调用图、以及解析问题清单（`parseIssues`）。
2. **L1 基础分类（5 层职责模型）**：结合语言通用规则与框架增强规则（Spring / MyBatis / Feign / FastAPI / Vue 3 / React 等），将单元划分为入口层（`entry`）、核心层（`function`）、出口层（`foundation`）、支撑层（`support`）与数据体（`data`），并支持人工与 Agent 带指纹和证据 ID 的分类裁决。
3. **L2 功能链路与 L3 业务模块**：从入口方法出发追踪调用链生成功能链路，在单工程内聚合为业务模块（支持自动投影、同锚点类新增方法自动继承归属、Agent 增量规划及人工锁保护）。
4. **L4 跨工程契约与 L5 业务域**：识别 HTTP / Feign 等跨工程调用契约，在项目工作台维度横切多个工程的确认模块组织业务域（区分 `core` / `support` 角色）。
5. **解耦架构与外挂专家模型**：通过 `hierarchy` 视图与 `UnitClassifyInput v1` / `export-classify` 协议，将存疑单元路由给外挂专家模型二次分类，与核心引擎解耦。
6. **回归与多栈验收基线**：提供 Spring、FastAPI、Vue 3 及模块边界的自动化验收标准，保证底层事实与上层聚合稳定性。

## 模块文档索引

| 文档 | 说明 |
|---|---|
| [分类体系与解耦架构简介](./分类体系与解耦架构简介.md) | 基础分类 → 功能链路 → 业务模块 → 业务域的层级模型、聚合根与专家模型路由 |
| [源码事实与分析验收](./源码事实与分析验收.md) | L0 源码事实结构、分析指标、已知限制与回归测试命令 |
| [分层归纳规范](./分层归纳规范.md) | L1–L5 分层职责边界、增量同步状态与归纳约束 |
| [功能链路与业务模块](./功能链路与业务模块.md) | 功能链路抽取、单工程模块聚合与业务域操作规范 |
| [静态分类与框架扩展](./静态分类与框架扩展.md) | 静态分类规则流水线与新语言/新框架接入方式 |
| [模块边界与回归验收](./模块边界与回归验收.md) | 模块拆分边界判定与回归验收准则 |
| [专家模型训练与微调指南](./专家模型训练与微调指南.md) | 外挂分类专家模型的数据导出、训练、微调与接入流程 |
| [分类规则目录（rules/）](./rules) | 被扫描工程的[后端通用](./rules/backend/README.md) / [后端框架增强](./rules/backend/框架增强规则.md)与[前端通用](./rules/frontend/README.md) / [Web](./rules/frontend/Web.md) / [移动与桌面](./rules/frontend/移动与桌面.md)规则 |
| [验收基线目录（acceptance/）](./acceptance) | [Spring](./acceptance/Spring静态分析验收规范.md) · [FastAPI](./acceptance/FastAPI静态分析验收规范.md) · [Vue 3](./acceptance/Vue3静态分析验收规范.md) 静态分析验收规范 |
