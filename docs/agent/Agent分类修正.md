# Agent 分类复核与人工修正

[协作规范](./静态分析与Agent协作规范.md) · [分层归纳](../classification/分层归纳规范.md)

## 先判断问题出在哪一层

| 现象 | 应检查的证据 | 合适的操作 |
|---|---|---|
| 漏声明、重载误连、调用错误 | 源码行、接收者、签名和候选 | 补 L0 最小用例，修复解析器 |
| 入口、核心、出口或其他职责不准确 | 单元事实、方法行为和 `ruleTrace` | L1 单元或方法裁决 |
| 功能中缺少调用分支 | 入口、方法边、运行时注册和方法职责 | 核对 L0 关系与 L1 职责后重算 L2 |
| 功能已正确但模块归属不合理 | 功能 ID、工程、已确认模块和人工锁 | L3 模块规划 |
| 工作台找不到连线 | 目标服务、请求路径、入口、调用方和功能归属 | 检查 L4 契约和投影，不能用业务域成员关系补出调用边 |
| 业务域范围过大 | 已确认模块、成员角色和选中的功能 | L5 业务域局部调整 |

## 处理复核队列

1. 用 `codial_classify_queue` 按 `projectId`、`stack` 或 `reasonTag` 查询。默认一次 20 条，上限 50。优先核对上游反馈与过期裁决。`rule-conflict` 表示最高票冲突，`unclassified` 表示未分类。`mode=all` 还包含已确认项。
2. 读取 `items` 中的 `unitId`、`fingerprint`、`evidenceRef` 和 `ruleTrace`。命中信息有来源、强度、角色和是否采纳。队列的方法与邻居列表可能被截断，用 `codial_unit_digest`、`codial_method_context` 继续定位。需要完整解释时用 `GET /api/classify/explain?unitId=…`，或在提供该工具的 Profile 中使用 `codial_classify_explain`。
3. 选择最小范围。普通方法用实际方法键，重载保留完整签名，例如 `find(String)`。单元可为五类职责，方法级裁决限入口、核心、出口。提交当前指纹、理由和非空证据数组。见[参数示例](./静态分析与Agent协作规范.md#51-分类裁决与规划示例)。
4. 批次失败时按字段路径修正。指纹失效时重读目标，先确认新方法和原目标的关系。整批验证通过后再应用。处理队列时按[分页约定](../classification/引擎分层与扩展契约.md#复核队列与客户端)防止漏项。
5. 回读目标、方法裁决和相关入口链路。必要时向 `codial_classify_revert` 提交 `targets` 数组。撤回方法裁决时保留原始 `unitId` 和 `method`。Agent 不能覆盖同一目标的人工结论。

## 回归清单

- 两个重载仅修改一个，另一个的角色及链路不变。
- 签名变化后保留 `staleMethods` 提示，旧结论不能按短名套到新方法上。
- 缺失证据、跨工程证据或错误目标不会造成部分写入。规则解释字段单独变化不应使人工指纹过期。
- 复核后保留 FastAPI 依赖、注册关系和原始调用事实。参见[引擎扩展测试](../../server/modules/classifier/engine/tests/extensions.rs)与[跨进程测试](../../tests/native/server.test.mjs)。
