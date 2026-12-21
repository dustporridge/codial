# 分层 Agent 优化与人工修正

> 当前接口以 [Rust MCP 工具](../../server/server/src/mcp.rs)为准。L2 独立补丁与 L4 关联复核是[重构目标](../ARCHITECTURE.md)。

[分层归纳规范](../classification/分层归纳规范.md) · [静态分类规则](../classification/静态分类与框架扩展.md) · [功能链路与业务模块](../classification/功能链路与业务模块.md)

分类写入参数、证据类型和批次报错示例见[协作规范第 5 节](./静态分析与Agent协作规范.md)。首次扫描、重扫和浏览均不要求连接 Agent。Rust 服务端已支持 L1 分类修正和 L3 模块提案。L2 根据生效的分类重新计算，独立的链路补丁仍在规划中。

## 1. 选择最小修正范围

| 发现的问题 | 应在哪层处理 | 提供给 Agent 的上下文 | 需要保留的结果 |
| --- | --- | --- | --- |
| 漏掉重载、同名方法误连 | L0 解析反馈 | 声明 ID、调用位置、接收者和候选证据 | 反馈解析器并补回归样例，不通过角色裁决补边 |
| 标有 Service 的类只封装缓存 | L1 职责 | 方法体、直接资源、注入与调用点、静态判据 | 单元或方法的角色修正，说明原因 |
| 取消订单缺少事件回调，或私有校验被展开成独立功能 | L2 链路 | 当前入口、方法边、订阅注册、辅助标记和局部源码 | 缺少调用证据时反馈 L0，仅在已有关系上调整展示或建议功能边界 |
| 订单和库存因为共用基础设施被合并 | L3 模块 | 功能摘要、候选归属及反证、依赖、已确认模块、可选业务文档 | 工程内模块提案，列出新增、移出、主次归属及依据 |
| 两个服务都提供相同的订单路径 | L4 工程关联 | 出口、原始与规范化契约、候选服务、网关映射 | 只提交目标选择和证据，保留未确认候选 |
| 只希望在工作台隐藏一个模块 | L5 视图 | 当前画布引用与布局 | 仅更新视图，无需裁决源码职责 |

优先修正问题的来源。例如链路已经正确，仅团队希望调整模块名称时，直接处理 L3。若基础职责错误导致链路缺失，先修正 L1，再由静态流程重算相关链路与模块。无法证实动态关系时保留疑点，不凭名称补出调用。

## 2. 当前可用的接口

以 Rust 的 [MCP 工具注册](../../server/server/src/mcp.rs) 为准。各层写入的对象不同，调用前检查工程和目标 ID。

| 环节 | MCP Profile | 读取 | 写入与回退 |
| --- | --- | --- | --- |
| L0/L1 基础分类 | `classify` | `codial_layer_status`、`codial_classify_queue`（分页自包含摘要）、`codial_unit_digest`、`codial_source_excerpt`（受控按需摘录） | `codial_classify_units`（必传 `fingerprint` / `reason` / `evidence`）、`codial_classify_revert` |
| L2 功能链路 | 自动派生 | `codial_functional_chains`（含 `quality` 质量计数） | 修正 L1 后重新计算 |
| L3 工程业务模块 | `module` | `codial_layer_status`、`codial_module_plan_context`（含锚点摘要与 `quality`，不含 `anchorFile`）、`codial_unit_digest`、`codial_source_excerpt` | `codial_module_plan_propose`（必传 `evidence`）、`codial_module_plan_apply`（对象级冲突校验）、`codial_layer_feedback` |
| L5 跨工程业务域 | `domain` | `codial_layer_status`、`codial_business_domains`、`codial_business_domain_context`、`codial_business_domain_plan_context`、`codial_contract_matches` | `codial_business_domain_plan_propose`（禁用 `auto:*`、`core`/`support`、`evidence`）、`codial_business_domain_plan_apply`、`codial_layer_feedback` |

### 方法级分类复核

1. 用 `codial_classify_queue` 缩小范围。可传 `projectId`、`stack`、`reasonTag`，例如 `{"projectId":"backend","reasonTag":"stale-override"}`。`strongCallers` 和 `strongCallees` 只列出已解析的方法调用涉及的单元。
2. 用 `codial_classify_explain` 查单元的静态依据、当前指纹、类级决策和 `methodDecisions`。过期项带有 `stale: true`。队列的 `staleMethods` 会保留原方法标识，方便找到已被删除或改签名的裁决。
3. 从当前队列的 `methods` 或单元的 `method.key ?? method.name` 取目标。普通方法使用 `find`，重载方法使用 `find(String)` 等完整标识，不能只传 `find`。方法只能调整到入口层、核心层或出口层。提交时沿用 `entry`、`function`、`foundation`。将读到的 `fingerprint` 随裁决提交，结构已变化时整批拒绝。
4. 复核后查询受影响的入口和功能链路。只撤回指定裁决时，向 `codial_classify_revert` 的 `targets` 数组提交原 `unitId` 和 `method`。Agent 不能覆盖或撤销同一目标的人工结论。

### 模块提案与规划目标

单工程调整使用[工程级 Agent 规划](../classification/功能链路与业务模块.md#工程级-agent-规划)，应用后统一写入 `codial/workspace.json` 的 `modules`（未应用草案位于 `moduleDrafts`）。旧版整批工作区替换工具（`codial_plan_propose`、`codial_propose_domains` 等）已彻底下线。

### L4 关联复核目标

优先修正引起误连的证据。若根因是浏览器通过网关将 `/api/orders` 改写成 `/orders`，记录适用的调用方、目标服务、环境和改写规则。只在对应范围重算匹配，保留原始 URL。单次人工选定一个目标不能自动推广到全部同路径请求。

目前没有独立 L4 裁决写接口。后续确认需同时校验来源出口、目标入口、规则版本和证据指纹。任一端消失或改签名时，旧裁决进入复核。不得通过修改 L1 职责或 L3 归属来强制制造跨工程边。[ACP 会话](./README.md) 通过内置 Codial MCP 调用相同的应用用例，分类写入仍受指纹和人工锁定约束。

## 3. 生效、比较与重扫目标

```text
源码与框架事实
  → L1 静态职责 + 有效分类覆写
  → L2 静态链路与出口引用
    ├─ L3 工程内自动归纳 + 已确认模块归属
    └─ L4 出入口契约候选 + 有效关联确认（规划）
  → L5 按需组合模块与连接
```

- **区分依据和结论**。保持源文件、符号、静态引用和资源声明可追溯。修正记录注明工程、目标、操作者、原因、证据和版本。屏蔽噪音边只改变分析视图，不能抹掉源码引用。
- **按层处理优先级**。人工锁定优先于未失效的已应用 Agent 修正，其次使用静态结论。L3 已确认归属优先于新候选。待审提案仅作预览。一个功能调用另一模块的功能时优先保留调用关系。
- **向下游重算**。L1 变化重新检查相关入口、方法和依赖。L2 补边在遍历前应用，主次标记在成链后应用。L3 调整只更新模块与视图，不反向改变方法职责。
- **可复核、可撤销**。重扫遇到目标删除、签名变化或约束冲突时显示差异，避免将旧修正套到同名对象。撤销时删除或恢复对应修正，再从受影响层重算。批量预览、逐项确认和回退能力按 [工作区记录](../spec/工作区开发记录与跨设备迁移设计.md) 落地。
- **限制上下文**。先给出未决项、冲突理由和变化摘要，需要确认时再取局部源码。用户选择只优化 L3 时，不要求 Agent 重新阅读整个工程。

## 4. 回归场景

1. 不配置 Agent 或意图文档，首次扫描仍可打开自动模块。框架增强保持启用。
2. 修正一个 L1 误判，相关入口和功能随之更新。单独撤销这项修正，无关人工结论保持不变。
3. 仅应用一条 L2 关系补丁，重算受影响的模块依赖，不直接修改已确认主归属。
4. 仅提议 L3 拆分，正式目录保持原归属。应用后核对主归属唯一、跨工程隔离及文档引用。下一次扫描保留确认结果。
