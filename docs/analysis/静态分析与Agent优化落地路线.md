# 静态分析与 Agent 优化落地路线

更新于 2026-12-19。适用 Vue 3、Java / Spring、Python / FastAPI。本文记录工作区交接状态和实施顺序。设计原则见[静态分析与 Agent 协作规范](静态分析与Agent协作规范.md)，验收口径见[源码事实与分析验收](源码事实与分析验收.md)。

**当前解析缓存版本为 v21。** 分析顺序为声明和调用点解析、基础角色推断、执行路径投影、功能聚合、功能内方法职责、模块及跨工程契约。分类复核只重建受影响的链路投影。字段引用保留在单元关系图中，不能凭字段引用构造执行链路。已注册的触发点不随类级复核消失。

## 一、当前进度

| 阶段 | 当前工作区已有 | 仍需验证或补齐 |
| --- | --- | --- |
| P0 证据解析 | ✅ 从类型化的 `Decision.evidence` 取值。队列、摘要提供 `evidenceRef`，校验 unit、method、table 与直接邻接（`unrelated_evidence` / `invalid_evidence`） | 后续可为间接证据提供可核验的逐跳路径 |
| P1 分类复核 | ✅ 全队列原因统计、ID 游标、人工锁提示、方法/调用/邻居截断提示（`totalStrongCallers/Callees` + `*Truncated`）、`validateOnly`、全分支 `structuredContent.error` 一致性、`tests/native/classify-evidence.test.mjs` 独立进程 4 组回归全通过 | 结合真实外部 Agent 实测端到端恢复 |
| P2 质量基准 | ✅ `fact_baseline.rs` 覆盖三语言 TP/FP/FN/Precision/Recall、禁止边断言、五步缓存一致性矩阵（冷扫/复用/改被调方/删目标/新增同名多实现）及 Vue 共享 API / Python 同名模块反例 | 抽取 frontend/backend/quantor/collector 脱敏真实工程样本 |
| P3 统一事实查询 | ✅ `Call` 支持 `resolution: resolved\|candidate\|unresolved`、`candidates` 候选集与 `reason`；`facts.rs` 返回 `candidate` 统计、候选与原因，支持 `snapshot_changed` 跨页校验，`domain` Profile 隔离已验 | 尚缺大工程性能压测与快照级索引复用 |
| P4 Java / Spring | ✅ 构造器与字段 `@Qualifier` / `@Resource(name=...)` / `@Primary` / `@Service("bean")` 绑定、无限定多实现与歧义重载保留 `candidate` 候选集（不伪造单边）、Controller 路径组合、MyBatis/Feign 回归 | 泛型复杂类型推断与真实 `backend` 工程基线对照 |
| P5 Vue 3 | 显式重导出优先、默认导出转发、排除类型重导出，覆盖共享 API 方法隔离 | 动态导入、运行时注册仍需样例 |
| P6 Python / FastAPI | 嵌套路由、类型绑定、异步调用、继承反例。首基类不确定时不强选后续基类 | 完整 C3 多继承解析待补 |
| P7 方法职责 | 功能级职责、关联功能边界、单功能关系节点、MCP 与 HTTP 复核、人工锁和历史 | 客户端独立复核面板仍待接入 |
| P8 工作台 | 三组服务关系、同路径不同端口、移除目标、代理变化、中间方法穿透及 HTTP 归属诊断 | 真实画布交互和未归属请求需持续核对 |

### 功能级复核协议

1. 调用 `codial_method_context`，读取 `featureRoles`、`fingerprint`、`declaration.evidenceRef.id`。同一方法在不同功能中可以有不同职责。静态角色有 core、helper、related、review。reason 保留静态判断依据，review 对象记录复核结果。
2. 通过 `codial_review_responsibility` 提交 `chainId`、完整 `methodId`、`fingerprint`、`role`、`reason`。先用 `validateOnly=true`，成功后再正式写入。人工接口为 `POST /api/review/responsibility`。仅允许调整功能内部方法的 core 或 helper，功能锚点和关联功能不能通过此接口更改。
3. 复核按功能和方法联合保存，复用现有复核历史与撤销。单元指纹变化后旧结果标为 staleReview。原始方法边和其他功能的职责保持不变。

### 诊断与基准

HTTP 出口 `status` 表示契约匹配，`linkedToFeature` 表示功能归属。未归属时检查 `linkReason`。

| 值 | 如何排查 |
| --- | --- |
| no_method_binding | 出口没有所属方法，检查初始化代码、请求封装和位置提取 |
| no_resolved_caller | 没有已解析调用者，检查未使用接口、动态分派和回调 |
| no_entry_trace | 有调用者，尚未获得入口到出口的链路，检查入口和中间绑定 |
| missing_feature_projection | 已有执行链路，检查功能聚合与出口投影 |

计时基准独立执行，避免将本机速度当作 CI 硬阈值。它生成 300 个 Java 文件，对冷扫和复扫的 300 条调用边、缓存命中量做断言。真实工程用下文的只读诊断工具另行核对。

```powershell
cargo test --manifest-path server/Cargo.toml -p codial-engine --test fact_baseline scan_timing -- --ignored --nocapture
```

## 二、长期边界

1. **静态事实优先。** 文件、类型、方法、参数、返回值、声明位置、引用、调用点由引擎生成。名称可参与作用域内符号查找，禁止仅凭目录或名称推断业务角色和调用对象。
2. **保留不确定性。** 一个调用点可有多个候选。只有具备唯一绑定依据时才写确定目标。区分源码显式调用、框架注册、组件渲染、依赖注入、跨工程契约匹配。
3. **方法职责单独判断。** 同一方法在不同功能中可承担不同职责。辅助方法仍参与追踪，画布可折叠，调用图保留。
4. **Agent 优化解释与归属。** L1 调整入口、核心、出口、支撑、数据体，L3 规划工程内业务模块，L5 规划跨工程业务域。Agent 发现源码事实缺失时提交反馈，不能用分类写入补造调用。

## 三、P1 收尾分类复核

修改入口为 `server/application/src/review/{mod,overlay}.rs`、`digest.rs`、`server/server/src/mcp.rs`、`acp/context.rs`。优先扩展 `tests/native/classify-evidence.test.mjs`。

### 建议按以下顺序补测试

1. **连续分页。** 在临时工作区构造 120 项混合原因，核对各原因之和等于待审总量。首传 `cursor: ""`，后续保持工程、栈、模式、原因筛选不变，续传 `nextCursor`，到 null 结束。提交两批并保留一条未决，检查其余 ID 无漏读、无重复。重扫或更改筛选后旧游标必须返回 `invalid_cursor`。
2. **摘要完整性。** 构造 30 个方法，末尾包含重载，单方法 15 个调用。队列只预览 16 个方法，摘要默认 24 个方法、每方法 12 个调用。用 `methodOffset` 接续 `nextMethodOffset`，再指定完整 `method` 键，以 `callOffset` 接续 `nextCallOffset`。缺失解析状态应显示 unknown。补测空页和邻居列表超过 12 项时的截断提示。
3. **预检与正式提交。** 用队列返回的真实值构造下列请求。预检前后对比裁决、历史和摘要。预检后插入人工裁决或修改源码并重扫，再正式提交，必须重新校验锁和指纹。批内有一项失败时整批不得落库。

```json
{
  "validateOnly": true,
  "decisions": [{
    "target": { "unitId": "<队列中的 unitId>" },
    "role": { "category": "component", "layer": "function" },
    "fingerprint": "<队列中的 fingerprint>",
    "reason": "该方法编排查询并调用两个已绑定的服务方法",
    "evidence": [{ "kind": "method", "id": "<unitId>#<完整方法键>" }]
  }]
}
```

4. **错误恢复。** 正式提交设置 `validateOnly: false`。检查文本和 `structuredContent.error` 的 code、path、retryable、suggestedTool。补齐无效方法键、空列表、类型错误等分支。人工锁应跳过，指纹过期应重读，重复目标应合并，禁止原样无限重试。
5. **证据相关性。** 分别测试自身、同工程直接邻居、同工程无关对象、跨工程对象、失效方法和表。当前直接邻接按单元判断，不能证明具体方法相关。后续给间接证据提供可核验的逐跳路径，保留明确拒绝原因。

当前游标绑定扫描时间和筛选条件，按单元 ID 前进。它不会冻结裁决和反馈。若游标之前出现新待审项，结束后重新读取 `codial_layer_status`，报告新增、锁定和证据不足项。旧 offset 模式继续用于只读浏览。

## 四、P2 建立可量化基准

优先扩展 `server/engine/tests/fact_baseline.rs`、`declarations.rs`、`resolution.rs`。每个样例包含最小源码、人工标注的预期声明与调用点、禁止出现的边、预期未解析点。预期结果独立编写，避免从当前引擎输出自动生成。

| 验收对象 | 对照方式 |
| --- | --- |
| 声明与归属 | 工程、文件、所属类型或模块、完整方法键、声明行。单独统计漏声明和错误归属 |
| 引用与调用 | 分开统计单元关系、调用点和去重后的方法边。递归和重复调用保留每个位置 |
| 解析质量 | 分语言报告 TP、FP、FN。精确率为 TP / (TP + FP)，召回率为 TP / (TP + FN)。分母为零时标为不适用 |
| 缓存一致性 | 冷扫、无修改复扫、仅改被调方、删除目标、新增同名实现。每步与全新扫描对比，排除时间和遍历顺序 |
| 真实工程 | 从 frontend、backend、quantor、collector 各抽取一条正常链路和一条争议链路，脱敏后缩成可提交样例 |

小样例要求预期确定边全部命中、禁止边为零。真实工程先建立基线，再按回归差异逐项复核。解析率只能描述覆盖情况，外部库或动态调用未解析本身不能证明错误。

## 五、P3 完善统一事实模型

| 位置 | 实施动作 | 验收 |
| --- | --- | --- |
| `server/domain/src/analysis.rs` | 统一声明 ID、作用域、类型引用、调用位置。区分原始类型文本、候选 ID、确定 ID 与绑定依据 | 重载可区分，位置缺失标未知，同名候选不会相互覆盖 |
| `server/engine/src/syntax/` | 各语言只采集语法事实，补齐字段、参数、返回类型、导入别名、继承、模板和回调位置 | 每项可追溯至声明文件与范围 |
| `server/engine/src/resolve.rs`、`languages/python/resolution.rs` | 在作用域、显式导入和接收者类型约束下筛选候选。记录外部依赖、动态接收者、多候选、缺失声明等原因 | 无法唯一绑定时保留候选，不写确定边 |
| `server/engine/src/graph.rs` | 从调用点生成正反向关系，区分声明、实际实现、框架绑定和显式调用 | 正反查询数量一致，聚合边去重不丢调用点 |
| `server/application/src/analysis/facts.rs` | 查询返回类型、候选、依据和扫描版本。测量索引构建耗时、内存和翻页成本，按需复用快照索引 | 重扫后旧索引失效，工程隔离，旧数据缺字段不会假装已解析 |

Agent 先用 `codial_unit_digest` 取完整方法键，再调用 `codial_method_context({unitId, method, direction})`。direction 取 incoming 或 outgoing。工程级排查使用 `codial_unresolved_calls({projectId})`。两者都按 `calls.nextOffset` 翻页。下一步补齐跨页快照变化校验，并确保业务域规划权限不开放源码级工具。

## 六、P4～P6 框架专项

三个专项共用 P2 样例格式和 P3 数据结构。每次先写一个失败样例，再修正提取或绑定，最后核对 MCP 返回值。

| 阶段 | 实施顺序 | 必测反例与出口 |
| --- | --- | --- |
| P4 Java / Spring | 构造器与字段注入 → 接口、泛型和重载 → 多实现及限定条件 → Controller 路径组合 → MyBatis、Feign 和 HTTP 客户端 | 同接口两个实现，无限定时仅保留候选，加限定后只命中目标。区分接口声明和实现。追到 SQL 或外部请求 |
| P5 Vue 3 | SFC 模板事件 → setup 与回调 → composable、Pinia action → 别名和重导出 → Axios 实例、baseURL 与代理 | 两个页面共享 API 文件，各自只能到达实际调用的请求。组件渲染和 emit 注册不能直接生成业务调用 |
| P6 Python / FastAPI | 包与相对导入 → 类型标注、实例字段、继承 → async / await → Depends 提供者 → 嵌套 include_router 和前缀 | 两个模块有同名方法，接收者不同不得串联。依赖注册与显式调用分开，动态依赖保留未知。验证两个服务的最终路径 |

推荐先做 Spring，因为它同时承接前端请求并访问两个 Python 服务。若 P2 标注发现某个框架存在大量漏声明，优先修复该框架的声明提取。

## 七、P7 方法职责与 Agent 协作

1. 以功能为上下文，汇总入口可达性、业务编排、状态写入、出口调用、局部复用等依据。输出核心、辅助或待复核及证据。不要用方法名、可见性或调用次数单独决定职责。
2. 为方法职责建立独立复核记录，包含功能 ID、方法 ID、指纹、理由、证据与人工锁。沿用预检、批量提交和撤销流程。当前 `classify_units` 的层级字段不能代替方法职责。
3. 在画布上先列核心方法，辅助方法可折叠。L1、L3、L5 分别执行前后比较声明、调用点、候选集、未解析点。允许展示和业务归属变化，禁止覆盖源码事实。

## 八、P8 四工程工作台验收

建立 frontend → backend → quantor / collector 的最小工作区。在 `server/application/src/portfolio/boundaries.rs`、`views`、`workbench` 与客户端逐跳对照。按实际请求方向检查，每条边记录源方法、请求、目标路由、两侧功能及模块 ID。

| 最早缺失的位置 | 优先检查 |
| --- | --- |
| 请求或路由未提取 | 框架语法、封装调用、动态路径、挂载前缀 |
| 有请求无目标 | HTTP 方法、路径参数、代理、服务地址、端口和多目标冲突 |
| 已匹配接口但没有功能 | 调用点是否解析、入口能否到达、辅助方法是否被错误过滤 |
| 有功能无模块 | 自动模块、已确认模块、人工锁和功能归属 |
| 服务端已有关系但画布无边 | 工作台投影、域筛选、节点 ID、去重和客户端过滤 |

加入同路径不同服务、删除目标、修改代理、未归类中间方法四组反例。业务域内共同出现表示业务协作，不能单独作为运行时调用证据。工作台应能解释缺边原因，并允许追溯原始证据。

## 九、执行命令与交付

从仓库根目录执行。常规开发先跑定向测试，发布验证再单独编译服务端。

```powershell
cargo test --manifest-path server/Cargo.toml -p codial-engine --test fact_baseline -- --nocapture
cargo test --manifest-path server/Cargo.toml --workspace --no-fail-fast
cargo build --manifest-path server/Cargo.toml --release -p codial-server
$env:CODIAL_TEST_BINARY = (Resolve-Path server/target/release/codial.exe).Path
node tests/native/classify-evidence.test.mjs
```

只读排查真实工作区时，将下方路径替换为实际配置文件。示例程序用于对照静态契约，不会写入实际工作区，也不能代替画布验收。

```powershell
$env:SHOW_UNMATCHED = '1'
cargo run --manifest-path server/Cargo.toml -p codial-application --example inspect_contracts -- 'D:\工作区\codial\workspace.json'
```

每阶段单独记录改动范围、通过的用例、指标变化、已知遗漏和下一项失败样例。框架专项和画布调整分开提交，方便定位回归。
