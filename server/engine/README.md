# Engine 静态分析维护指南

引擎输入为工程源码、扫描配置和可选的解析缓存。验收样例见 [Spring](../../docs/classification/acceptance/Spring静态分析验收规范.md)、[Vue 3](../../docs/classification/acceptance/Vue3静态分析验收规范.md)、[FastAPI](../../docs/classification/acceptance/FastAPI静态分析验收规范.md)。参考工程的路径和业务符号只出现在验收测试。

详见[模块边界与回归验收](../../docs/classification/模块边界与回归验收.md)，包括注册、分层版本和复核提案。

## 新规则应放在哪里

技术栈通过 registry.rs 组合 Profile 和 ProjectPass。Profile 负责源码预处理、声明提取、单文件增强。ProjectPass 分为 prepare、bind 和 infer。复核重建只执行 bind 与投影，避免覆盖裁决。新规则需同时检查相应的提取修订、图版本和增量回归样例。

| 扩展 | 维护入口 |
|---|---|
| Java 声明、Spring 方法增强 | languages/java/mod.rs 提取声明，frameworks/spring/extract.rs 按声明顺序匹配方法和构造函数。新增成员类型需同时检查两个遍历器 |
| Python 局部流与框架 | languages/python/flow.rs 通过 Extensions 传递作用域，registry.rs 装配 FastAPI、数据库和测试框架回调 |
| Python 跨文件分析 | semantic/python.rs 组织角色推断，frameworks/fastapi/dependency.rs 维护依赖关系，integrations/python_resources.rs 绑定数据库和缓存操作 |
| TS 与页面 | languages/typescript 采集声明，frameworks/web.rs 分析路由，frameworks/vue/sfc.rs 保留原文件行号 |

以下路径相对 engine。


| 代码位置 | 职责 | 改动后应验证 |
| --- | --- | --- |
| `src/scan.rs` | 选择文件、加载缓存、组装工程 | 同文件多个声明、文件删除、旧版本失效 |
| `src/syntax/` | 读取单文件 AST、保留行号、声明、导入和未绑定的语法信息 | 修改被引用文件不应要求重读所有调用方 |
| `src/resolve.rs`、`src/languages/python/resolution.rs` | 按作用域、类型、注入条件和参数选择目标 | 目标缺失、同名候选、错误限定符 |
| `src/graph.rs` | 构建工程级关系，标注每个调用点的目标或候选 | 两个调用点可以共享一条方法边 |
| `src/frameworks/spring/semantics.rs、src/semantic/frontend.rs、src/semantic/python.rs` | 框架级跨文件绑定、推断和派生资源 | 被调方变化后撤回旧推断，不重写人工角色 |
| `src/semantic/chains.rs`、`src/graph/trace.rs` | 入口可达路径、出口来源和单独的事件路径 | 页面汇总与具体事件区分，禁止串入其他方法 |
| `src/exits.rs` | 为每个资源操作分配稳定 ID | 同一方法的重复资源操作各有 ID |

## 缓存规则

修改本地语法提取或影响持久化结果的规则时检查 `scan::PARSER_VERSION`。旧快照新增字段要有反序列化默认值。生产入口 indexed_project 只使用单文件局部事实构建待解析单元。缓存诊断随文件事实复用。调用目标缓存按命名空间和调用来源验证，工程投影在每次扫描时重新生成。

以 SQLAlchemy 为例，`integrations/python_db.rs` 保存执行方法、行号、操作和模型局部名。`semantic/python.rs` 根据导入和继承重新确认模型及表名。只改模型文件也应更新未修改仓储方法的出口。调用方和被调方都要覆盖别名、遮蔽及证据不足场景。

## 验证方式

在仓库根目录运行下列命令。真实样本测试直接扫描三个目录，不读取 Agent 结果或修改工作区数据库。未提供参考工程时默认跳过该项。

```powershell
cargo test --manifest-path server/Cargo.toml -p codial-engine --test framework_evidence
cargo test --manifest-path server/Cargo.toml --workspace --no-fail-fast
$env:CODIAL_REFERENCE_ROOT = 'D:/codes/version2/Attribution_Analysis'
cargo test --manifest-path server/Cargo.toml -p codial-engine --test reference -- --ignored --nocapture
```

真实测试分别验证页面事件、服务端入口与出口、下游数据库和缓存操作，并用同一 HTTP 方法和标准化路径比对。这项测试无法证明运行时选用了哪个部署地址。服务匹配与模块投影另由 application 的四工程测试负责。

## Python 角色审计

在仓库根目录运行 `cargo run --manifest-path server/Cargo.toml -p codial-engine --example role_audit -- <工程目录>`。输出 TSV，每行对应一个单元，包含文件、声明类型、符号、方法数、静态角色、基类与主判定依据。请按文件、类型和符号对照两次结果，单独核对已分类单元之间的迁移。

- `languages/python/scope.rs` 处理模块声明和脚本守卫，`resources.rs` 在方法作用域内追踪资源调用，`routes.rs` 负责路由挂载。
- `semantic/python.rs` 每次用当前工程重建继承、注册和资源绑定。PythonFacts.roleEvidence 描述静态主角色依据，复核人可另选主角色。主角色不能替代完整资源点和调用图。
- 新增证据类型时，在 `tests/framework_evidence.rs` 加入同名遮蔽、动态值和跨文件变化等反例。语法事实结构或采集方式变化时更新 scan.rs 的 PARSER_VERSION。

### v21 类型传播与调用审计

- `languages/python/flow.rs` 记录消费方法、调用点序号、生产者及其使用方式。跨文件类型在 `languages/python/resolution.rs` 按生产者所在模块的导入环境解释。不要把跨文件解析结果写回语法缓存。
- 同步、异步工厂、上下文管理器和依赖提供者分别处理。生成器必须包含当前作用域的 yield，with 还要求相符的 contextlib 装饰器。Depends 提供者是 dependency 关系，不虚构函数体调用。
- 抽象方法和 Protocol 方法的显式子类实现进入候选列表。看不到运行时绑定时，不因候选只有一个就认定执行目标。多继承线性化、动态注入和隐式结构化协议仍有局限。
- role_audit 的 scope 是审计标签。declarations、test_framework、script、other 用于分组，不删除原始单元。test_framework 需要有框架证据，普通断言不够。resolved、candidate、unresolved 按方法体调用点计数，包含外部库和内建函数，不能直接折算为准确率。
- 应用层 responsibilities 按功能链路计算职责。已确认出口优先于辅助提示，编排需要多个不同目标和分支，辅助提示还需链路内有调用方。人工复核仍使用原有指纹校验。
