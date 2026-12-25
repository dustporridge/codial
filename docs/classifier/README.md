# Classifier · 设计、使用与维护

[总览](../README.md) · [新增语言、框架与缓存失效](扩展与缓存.md) · [测试与四工程验收](分析验收.md)

`codial-classifier` 负责从源码提取声明、还原调用、判定职责并组织业务视图。所有语言随服务端编译，按工程证据激活框架增强。离线扫描可直接使用。静态分析优先保证声明、签名、引用和调用的可追溯性。业务语义越强，越需要 Agent 和人工复核。

## 分类核心原则

1. **事实优先**。先还原声明、所有者、方法签名、引用和调用点。文件不等于类，字段引用不等于方法调用，框架推导成员与源码声明分开计数。
2. **证据可追溯**。名称、路径、目录或后缀不能单独决定职责。框架契约须结合导入、接收者类型、注册关系或明确的执行行为验证。
3. **宁缺毋滥**。歧义保留候选，证据不足保留未分类并说明原因。先保证精确率，再提高召回率。禁止为单个工程定制规则。
4. **职责与行为正交**。保持入口、核心、出口、支撑、数据体五种主职责。声明性质、作用域、触发器和资源行为独立记录。业务服务可以访问 Redis，配置类也可以包含启动入口。
5. **按层验收**。L0 以编译器或独立语法树核对，L1 对比有证据的人工标注，L2 验证真实可达路径，跨工程契约保留原始值与匹配值。禁止通过覆盖率代替正确性。
6. **分清复核范围**。测试、生成代码和纯契约单独统计。静态规则允许无法判定业务边界，Agent 可补充语义，不能改写源码事实。
7. **独立对照**。先冻结工程与独立初评，再运行静态扫描。把差异分为事实缺失、规则误判、合理未知、参考错误和定义分歧。Agent 输出也必须核验。
8. **持续回归**。规则修复同时增加命中与反例，验证冷扫、复扫、复核及其他语言工程。预期变化逐项解释，保留旧基线。

## 从一个功能入手

以“取消量化任务”为例。先在前端工程找触发取消的页面和请求方法，再核对后端入口、业务方法以及向量化服务发出的请求，最后到工作台确认服务之间的连线。

| 层级 | 要回答的问题 | 核对依据 |
|---|---|---|
| L0 源码事实 | 哪个方法调用了谁 | 文件、声明范围、方法键、接收者、绑定来源。多目标保留候选，缺证保留未解析 |
| L1 基础分类 | 类和方法承担什么职责 | 入口、核心、出口、支撑、数据体。未分类表示证据不足。核心方法排在辅助方法之前 |
| L2 功能链路 | 从哪个触发点能走到哪些资源 | 入口注册、实际调用边、支撑节点、可达出口。字段引用本身不构成调用 |
| L3 业务模块 | 一个工程内哪些功能应该一起维护 | 功能 ID、已确认归属、人工锁。自动分组可作为复核起点 |
| L4 跨工程关系 | 请求能否匹配另一个工程的入口 | 请求方法、规范化路径、服务或端口线索及双方功能归属 |
| L5 业务域 | 哪些模块共同支撑一个业务目标 | 已确认模块、核心或支撑角色、涉及的功能范围 |

界面上的“核心”和“出口”在既有数据协议中分别使用 `function` 和 `foundation`。单元主职责与实际行为分别记录。例如 Vue 页面可以属于核心，同时保留它发出的 HTTP 请求。

## 七个目录怎么分工

| 目录 | 负责内容 | 典型修改 |
|---|---|---|
| [model](../../server/modules/classifier/src/model) | 单元、方法、索引、规划和复核模型 | 增加可序列化的事实字段 |
| [languages](../../server/modules/classifier/src/languages) | 语言驱动、语法、解析、框架与规则 | 修复重载、注入、路由或组件关联 |
| [analysis](../../server/modules/classifier/src/analysis) | 通用扫描、图、职责、仲裁与链路投影 | 修复跨语言共有的边去重、循环或可达性问题 |
| [planning](../../server/modules/classifier/src/planning) | 功能视图、模块、契约、业务域和工作台投影 | 已匹配接口没有出现在模块连线上 |
| [enhancement](../../server/modules/classifier/src/enhancement) | 证据校验、诊断、人工和 Agent 裁决 | 解释冲突、撤回单个方法的误判 |
| [storage](../../server/modules/classifier/src/storage) | SQLite 快照、增量索引、复核记录 | 重启后缓存丢失或历史读取异常 |
| [service](../../server/modules/classifier/src/service) | 监听、扫描编排、查询和摘要 | 修复 MCP 返回的事实或桌面功能列表 |

## 一次扫描如何变成画布

1. [扫描服务](../../server/modules/classifier/src/service/scans.rs) 读取快照和索引，按工程调度。[文件管道](../../server/modules/classifier/src/analysis/pipeline/scan.rs) 探测语言、解析文件并复用未变的声明。
2. [分析管道](../../server/modules/classifier/src/analysis/pipeline/mod.rs) 完成框架绑定，构造类引用和方法调用图。规则基于同一批事实投票，[仲裁器](../../server/modules/classifier/src/analysis/classify/arbiter.rs) 统一选择职责并保留冲突证据。
3. [链路投影](../../server/modules/classifier/src/analysis/chains/mod.rs) 追踪入口和可达出口。[复核叠加](../../server/modules/classifier/src/enhancement/review/overlay.rs) 应用有效裁决。人工修改角色不能补出一条缺失的方法调用。
4. [有效视图](../../server/modules/classifier/src/planning/views/mod.rs) 生成可浏览的功能。[契约匹配](../../server/modules/classifier/src/planning/boundaries.rs) 和[工作台投影](../../server/modules/classifier/src/planning/projection.rs) 将工程间调用归到具体模块。

## 如何处理异常

- **调用错误**先在源码层核对声明、导入和方法签名。先补最小失败用例，再修对应语言的解析器。
- **调用正确但职责错误**检查 `ruleTrace` 和事实证据。只涉及某个重载时按完整方法键裁决，参见 [Agent 复核](../agent/协议与工具.md)。
- **有业务域却没有连线**分别检查出口、入口、匹配目标、功能归属和当前业务域过滤。一个出口可能被多个功能使用，出口数和画布边数不要求相同。
- **重扫才恢复正常**对比冷扫与复扫结果，优先检查语法版本、绑定指纹和外部配置文件是否被监听。

[对外入口](../../server/modules/classifier/src/lib.rs)保持简洁。通用分析不访问工作区数据库、Agent 或业务规划。新增能力后在 `server` 运行 `cargo test --locked -p codial-classifier`。

## 维护约束

源码声明、调用证据与可修订的职责分开维护。名称和路径不能单独证明业务职责。缺证保留未解析，多个候选保留歧义。复核只改变有效角色和派生视图，不能补造调用。查询和编排由 service 负责，planning 与 enhancement 只依赖下层数据契约，禁止反向调用 service。

[records.rs](../../server/modules/classifier/src/model/records.rs) 集中读取快照记录，供查询、复核和规划共用。链路投影只借用单元切片，返回入口与链路。对外从 crate 根使用 `scan`、`review`、`views` 和 `CLASSIFY_EVIDENCE_KINDS`。内部分析与增强模块不作为外部调用入口。
