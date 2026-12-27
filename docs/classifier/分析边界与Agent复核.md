# 分析边界与 Agent 复核

[功能总览](README.md) · [静态分析与分类体系](静态分析与分类体系.md) · [扩展与缓存](扩展与缓存.md)

本篇说明静态分析“做到什么程度就足够”，哪些不准确或未知是设计上允许接受的，以及 Codial 如何通过分层同步门禁把剩余问题交给 Agent 或人工复核。

[增量同步状态](../../server/app/src/workflows/sync_state.rs) 计算 L1/L3/L5 待处理项；[提案校验门禁](../../server/modules/classifier/src/enhancement/agent.rs) 约束 Agent 写入；[复核覆盖层](../../server/modules/classifier/src/enhancement/review/overlay.rs) 负责将裁决无损叠加到静态快照上。

## 1. 静态分析的能力边界：哪些“不准”可以接受

Codial 坚持 **宁缺毋滥（精确率优先于召回率）**，将静态分析结果划分为四类边界：

| 现象 | 是否可接受 | 处理方式 |
|---|---|---|
| **事实错误**（漏声明、把字段当调用、重载选错、删文件后残留） | **不可接受** | 必须在对应语言驱动/解析器修复，不能用 Agent 覆盖掩盖 |
| **规则平票或证据不足导致 `unclassified`** | **可接受** | 静态分析如实保留 `unclassified` 与冲突 trace，转交 L1 复核 |
| **依赖命名/目录猜测得到的低置信度分类**（`roleSource` 为 `name` / `guess` / `framework-hint`） | **可接受（标记待复核）** | 先给出可用初值，同时计入 `l1LowConf` 等待 Agent/人工确认 |
| **动态反射、纯业务语义归属**（该划进哪个业务模块、跨工程属于哪个业务域） | **可接受（静态不做臆测）** | 静态仅给出 `auto:` 自动分组起点，由 L3/L5 规划与 Agent 完成业务归纳 |

核心原则：**静态分析负责“代码事实 + 强证据职责”，Agent 负责“弱证据消歧 + 业务语义归纳”**。任何复核裁决都不能篡改 L0 源码事实，也不能凭空补造一条不存在的方法调用边。

## 2. L1 / L3 / L5 增量同步门禁

`codial_sync_state`（[sync_state.rs](../../server/app/src/workflows/sync_state.rs)）按工程与工作台聚合三层健康度，告诉 Agent 和用户“还差什么、该不该介入”：

| 层级 | 追踪指标 | 含义与触发条件 |
|---|---|---|
| **L1 单元分类** | `l1Unclassified`、`l1LowConf`、`l1Stale`、`l1Orphan` | 未分类单元、低置信度猜测单元、源码变更导致旧复核指纹失效的单元、已删除源码遗留的孤儿裁决 |
| **L3 业务模块** | `autoModules`、`confirmedModules` | 仍停留在静态自动聚类（`auto:` 前缀）尚未确认的模块数 |
| **L5 业务域** | `dirtyDomains`、`unassignedConfirmedModules` | 成员变更失效的业务域、以及已确认但尚未归属任何业务域的模块 |

系统据此给出 `needsAgent` 与 `recommendedAction`（如 `classify_incremental`、`module_incremental`、`domain_incremental`、`none`），使 `/codial` 同步命令按需增量推进，不重复扫描或重规划已稳定的部分。

## 3. Agent 复核提案的硬校验门禁

Agent 或外部模型不能直接改写分类结果，必须通过 [ProposalIndex](../../server/modules/classifier/src/enhancement/agent.rs) 的统一证据门禁（区分 `Manual`、`ExternalAgent`、`ExpertModel` 三种来源）：

1. **指纹校验（`fingerprint`）**：每个决策必须携带当前单元的结构指纹（[decisions.rs](../../server/modules/classifier/src/enhancement/review/decisions.rs)），源码发生实质变更后旧指纹自动失效，防止陈旧结论误覆盖新代码。
2. **理由与证据必填**：自动化来源（Agent/模型）必须提供非空 `reason` 与合法的分类证据（指向真实存在的单元、方法或关联边）。
3. **方法级精准定位**：当只修正某个重载方法的层级时，必须提供唯一方法键（含参数类型）且目标角色必须指定 `component` 层级。
4. **锁与写入隔离**：只有 `review` 模块持有写入与锁定权限；人工锁定的裁决不会被后续自动扫描或普通建议覆盖。

## 4. 复核覆盖层的生效机制

静态扫描产物与复核裁决在 SQLite 中分开存储（[reviews.rs](../../server/modules/classifier/src/storage/reviews.rs)）：

- 每次扫描结束后，[overlay.rs](../../server/modules/classifier/src/enhancement/review/overlay.rs) 按指纹匹配将有效裁决叠加到单元与方法上，重算派生角色与受影响工程的链路视图。
- 仅证据或来源变化、主职责未变时，跳过链路重算以降低开销。
- 撤回某条裁决即可立即恢复静态规则结果，无需重新扫描全工程。

## 5. 回归观察点

- 验证源码方法签名修改后，旧复核条目被标记为 `l1Stale` 而不会静默套用。
- 验证 Agent 提交缺少 `fingerprint`、无有效证据或目标单元不存在的提案时，门禁返回结构化 `ReviewIssue` 拒绝写入。
- 验证确认全部 L1/L3/L5 后，`codial_sync_state` 返回 `needsAgent: false`、`recommendedAction: "none"`。
