# 静态分析与 Agent 协作规范

[接入](./README.md) · [分层模型](../classification/分层归纳规范.md) · [分类复核](./Agent分类修正.md)

## 1. 选择任务范围

从 `server` 目录运行 `cargo run -- mcp --root <工作区目录> --profile classify --read-only` 可以提供只读分类工具。工具由 [Profile 注册表](../../server/server/src/mcp.rs)与[参数定义](../../server/server/src/mcp/schema.rs)决定。连接后以 `tools/list` 为准。未识别的 Profile 名会解析为 `all`，请核对参数，不能依靠拼写错误限制权限。

| Profile | 工作对象 | 主要能力 |
|---|---|---|
| `plan` | 当前工作区 | L1 分类、L3 模块、L5 业务域的增量规划 |
| `project` | 指定工程 | 分类与模块规划，不含业务域写入 |
| `classify` | 单元和方法 | 队列、摘要、调用、受控摘录、分类裁决与撤回 |
| `module` | 单工程功能 | 模块规划上下文、提案、应用和反馈 |
| `domain` | 跨工程模块 | 业务域上下文、契约、提案、补丁、应用和反馈 |
| `spec-plan` | 新需求 | 获取可关联目标和事实，唯一写工具为 `codial_spec_create` |
| `spec` | 已有关联记录 | 只读查询独立 Spec、上下文、功能与契约 |
| `dev` | 开发和排查 | 工程、调用和变更摘要，含旧档案工具，写权限按实际清单核对 |
| `all` | 综合调试 | 全部已注册工具，包括 `codial_classify_explain`。只读模式下不提供写工具 |

## 2. 先查同步状态

- `codial_sync_state` 返回待处理范围。工作台同步可依次处理 L1、L3、L5。工程同步只处理目标工程的 L1 与 L3。范围中没有待处理项时无需重复提交。
- L0 声明、符号和调用来自分析引擎。L2 功能由实际调用与有效职责派生。L4 由来源出口、服务边界与入口匹配。Agent 可以指出缺口，不能通过角色或归属裁决伪造这些事实。
- `/codial` 展开的[同步动作](../../server/server/src/acp/actions.rs)要求按需直接应用规划。希望先审阅时使用独立提案流程，提交前核对 `apply` 和人工锁。

## 3. 控制读取范围

先查结构摘要、方法上下文和未解析调用，必要时才请求 `codial_source_excerpt`。使用实际工具返回的标识。目录、名称和注释不能单独作为职责依据。外部 Agent 仍可能访问本地资源，审计计数仅反映宿主可观察到的操作。

## 4. 分页与并发

只读浏览可以使用 `nextOffset`。边读边写时首轮传 `"cursor":""`，后续传返回的 `nextCursor`。不得同时传 `offset`。重扫后或切换筛选条件时重新开始。模块和业务域规划各有独立版本，不能混用 revision。见[复核队列契约](../classification/引擎分层与扩展契约.md#复核队列与客户端)。

## 5. 写入与冲突规则

### 5.1 分类裁决与规划示例

**L1 分类裁决**。先读取 `codial_classify_queue` 或 `codial_unit_digest`，从同一条结果取 `unitId`、`fingerprint` 和 `evidenceRef`。对 `codial_classify_units` 的每一条裁决分别填写非空 `evidence` 数组。下例中的 ID 和指纹必须替换为实际值。

```json
{
  "decisions": [{
    "target": {"unitId": "<unitId>"},
    "role": {"category": "component", "layer": "entry"},
    "fingerprint": "<fingerprint>",
    "reason": "该单元注册了 GET /items 处理方法",
    "evidence": [{"kind": "unit", "id": "<unitId>"}]
  }]
}
```

| kind | id 来源 | 当前校验 |
| --- | --- | --- |
| unit | 队列或摘要中的 `evidenceRef.id`，也可引用同工程邻居 | 同工程存在该单元 |
| method | `<unitId>#<methods[].key>`，重载保留参数类型 | 同工程、精确匹配唯一方法 |
| table | 目标单元或其方法的表键 | 目标的静态记录包含该表键 |

方法级裁决另填 `target.method`，值为 `methods[].key`。展示用的静态解释条目含 `value` 等字段，不能直接复制到写入参数。每个证据对象只接受 `kind` 和 `id`。服务端核验引用，业务相关性仍需结合 `reason` 复核。L3 和 L5 各有独立证据类型。

错误如 `decisions[1].evidence[0]` 指向第二条裁决的第一项证据。校验失败时整批不落库，修复后再提交。若指纹过期，先重新获取目标摘要并核对变化。成功写入可能改变队列排序与总数，继续处理前重新查询，避免沿用旧偏移量跳过待复核项。

**L3 和 L5 规划**

以下是 `tools/call` 的 `arguments` 示例。占位符必须用同一版本查询所得的真实 ID 替换。先查 `codial_module_plan_context`，再用 `codial_module_plan_propose` 提交。不能把计划新增的 ID 当成已存在的功能。

```json
{
  "projectId": "<工程ID>",
  "revision": "<工程规划版本>",
  "modules": [{
    "id": "market-kline",
    "name": "K线行情",
    "summary": "查询与维护证券行情",
    "rationale": "查询入口与行情资源属于同一业务能力",
    "evidence": [{"kind": "chain", "id": "<查询功能ID>"}],
    "chainIds": [{"chainId": "<查询功能ID>", "name": "查询K线", "group": "行情查询"}]
  }]
}
```

`market-kline` 在此代表新建模块，必须检查 ID 未被人工模块或其他工程占用。新模块 ID 禁用 `auto:` 前缀。提交增量只移动列出的功能。同工程再提交会替换未应用草案，不能逐页提交后假设草案自动累积。应用传 `projectId` 和刚返回的 `proposalId`（服务端按涉及链路做对象级冲突校验）。

L3 应用后，用 `codial_business_domains` 查看当前工作区的业务域，用 `codial_sync_state` 和 `codial_business_domain_plan_context` 读取 L5 状态和 revision。下面给出 `codial_business_domain_plan_propose` 的参数。

```json
{
  "revision": "<业务域规划版本>",
  "domains": [{
    "id": "market-insights",
    "name": "行情分析",
    "summary": "从自选股页面查看证券行情",
    "rationale": "页面请求与行情查询入口匹配，双方功能职责一致",
    "evidence": [{"kind": "module", "id": "market-kline"}],
    "members": [
      {"projectId": "<前端工程ID>", "moduleId": "<自选股模块ID>", "scope": "selected", "role": "support", "chainIds": ["<查看行情功能ID>"]},
      {"projectId": "<后端工程ID>", "moduleId": "market-kline", "scope": "all", "role": "core"}
    ]
  }]
}
```

业务域的 `all` 成员跟随模块功能变化，`selected` 只引用列出的功能。一个域内同模块只出现一次。冲突时重新读取待审版本与现有归属，保留未涉及的成员和人工锁。跨工程模块关系以工作台读取结果为准。局部调整可用 `codial_business_domain_plan_patch`。

## 6. 验收

提交后核对分类指纹、方法级影响、模块归属与域成员。接口发生变更时，还需检查来源出口、提供方入口、契约状态和工作台投影。参考[四工程回归](../classification/模块边界与回归验收.md)。
