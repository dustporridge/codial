# Engine 静态分析维护指南

[分析契约](../../../../docs/classification/引擎分层与扩展契约.md) · [回归验收](../../../../docs/classification/模块边界与回归验收.md) · [Spring](../../../../docs/classification/acceptance/Spring静态分析验收规范.md) · [Vue 3](../../../../docs/classification/acceptance/Vue3静态分析验收规范.md) · [FastAPI](../../../../docs/classification/acceptance/FastAPI静态分析验收规范.md)

引擎读取工程源码、扫描配置与可选解析缓存，输出源码事实、职责和调用链。工作区数据库、人工复核与 Agent 通信由上层负责。参考工程专有的业务标识仅用于验收测试。

| 修改目标 | 入口 |
|---|---|
| 语言与框架注册 | [注册表](src/core/registry.rs) 和 [扩展契约](src/core/traits.rs) |
| 文件遍历、缓存与调度 | [pipeline](src/pipeline) |
| Java、Python、TS/JS 声明 | [languages](src/languages) |
| Spring、FastAPI、Vue 等框架事实 | [frameworks](src/frameworks) |
| 符号解析、跨单元调用、链路 | [graph](src/graph) |
| 分类证据、规则冲突 | [classify](src/classify) |
| 增量索引、复核和有效视图 | [上层 Classifier](../src) |

修改解析、绑定或分类时，同时核对缓存失效版本、冷暖扫描一致性、同名符号与不确定调用。基线文件放在 Cargo 的 target 下，不提交本机工程快照。

在 server 目录执行 `cargo test --locked -p codial-engine`。完整四工程对照和运行时导入命令见[服务端验收](../../../../docs/server/README.md#交付检查)。
