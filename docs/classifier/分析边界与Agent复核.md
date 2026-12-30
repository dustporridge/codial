# 分析边界与 Agent 复核

[功能总览](README.md) · [静态分析与分类体系](静态分析与分类体系.md) · [扩展与缓存](扩展与缓存.md)

本篇说明静态分析“做到什么程度就足够”，哪些不准确或未知是设计上允许接受的，以及 Codial 如何通过分层同步门禁把剩余问题交给 Agent 或人工复核。

[ChangeSet](../../server/modules/classifier/src/incremental/mod.rs) 在同一份投影视图上判定任务。[工作流](../../server/app/src/workflows/sync_state.rs) 汇总状态，[提案校验](../../server/modules/classifier/src/enhancement/agent.rs) 约束 Agent 写入，[复核覆盖层](../../server/modules/classifier/src/enhancement/review/overlay.rs) 将有效裁决叠加到静态快照上。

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

同一工程、同一快照、默认筛选条件下，`codial_sync_state` 的 `summary.l1Pending`、`codial_layer_status` 的 `l1.reviewQueueTotal` 和 `codial_classify_queue` 的 `total` 相等。状态查询只读，不会改写旧裁决或确认基线。

| 层级 | Agent 待办 | 自动处理和人工复核 |
|---|---|---|
| L1 基础分类 | 同一单元只进一次队列。主原因依次为未解决反馈、过期裁决、规则冲突、未分类、低置信度、方法冲突 | 人工锁按单元和方法分别生效。测试、生成代码和未分类的纯契约默认跳过常规复核。缺失单元的旧裁决保留在 `orphanDecisions` 中 |
| L3 业务模块 | 未归属、自动模块中的链路，以及已确认但业务边界改变且未锁定的链路。用 `module_plan_context(filter="pending")` 分页 | 已继承的链路计入 `autoInheritedChains`。消失的链路计入 `staleModuleChains`，保留旧引用，不能提交消失的 ID |
| L5 业务域 | 未归属的确认模块，以及成员范围、职责、业务边界或关联契约变化的 Agent 业务域。也保留显式脏标记和缺失成员检查 | 人工业务域需要复核时进入 `humanDomains`。工程过滤只涵盖关联该工程的业务域 |

`pending`、`needsAgent` 和 `recommendedAction` 只反映 Agent 能处理的任务。人工待办见 `needsHuman`、`summary.humanPending` 和各层明细。已确认数据的原始计数（例如 `staleDecisions`）可能覆盖同一单元的多条裁决，不能相加推算待办。

MCP 的 `classify_queue` 默认 `mode="review"`，`mode="human"` 可只读查看仍存在且需人工复核的单元。`mode="all"` 还包含已确认和排除项。HTTP 复核界面沿用原有的合并列表。同一单元的类裁决与方法裁决可以分别属于人工和 Agent。只处理未被 `humanLocked` 或 `lockedMethods` 保护的目标。

### 指纹、身份与确认时机

扫描沿用文件内容和解析器版本缓存、符号绑定缓存，静态管线重建派生视图。一个文件可产生多个代码单元。每层独立核对上次确认时依赖的证据，查询状态不会自动确认变化。

- **L1**　`classifyFp` 覆盖声明、方法签名、路由、资源等分类证据。`methodFp` 还检查目标方法的调用和出入口。裁决使用 `reviewFp` 核对目标和引用证据，普通内部调用变化可保留类级裁决。旧记录只有能对上旧快照的结构指纹才会升级。
- **L2 → L3**　`topologyFp` 比较方法、有向调用边、入口、出口与关联链路。`boundaryFp` 比较业务边界。只有拓扑变化时报告 `driftedChains`，边界变化时计入 `changedChains` 并按锁分流。确认归属时更新引用基线，即使复核后仍归原模块也要显式确认。
- **L4 → L5**　业务域按成员记录 `memberFp`、`boundaryFp` 和 `contractFp`。选定链路的成员只比较所选子集及其关联契约。变更原因见 `l5.dirtyDomains[].reasons`。草稿、空补丁和其他域的确认都不会清除当前域的待办。
- **迁移**　同工程、同技术栈下对消失和新增的对象做一对一匹配。沿用 `stableId`，通过别名投影已有引用。重名、复制、拆分等证据不足时保留原裁决和引用，避免误迁移。旧规划缺少指纹时从上次已保存的扫描快照提取基线，后续显式保存规划时持久化。

### 分层同步

工作台 `/codial` 先读 `codial_sync_state`。提交基础分类后重读，再按最新待办处理模块。模块写入后再次重读，分别查询未归属模块和待复核业务域。单工程同步只处理该工程的 L1、L3 和工程文档。分类队列清空后仍须独立检查 `codial_note_sync_state`，仅更新缺失或过期的文档。

桌面目录数字只统计可交给 Agent 的分类任务，感叹号表示有人工待办。悬停工作台或工程名可查看复用、继承、内部变化和缺失引用。数量反映当前快照，不能直接折算为本次节省的 Token。

## 3. Agent 复核提案的硬校验门禁

Agent 或外部模型不能直接改写分类结果，必须通过 [ProposalIndex](../../server/modules/classifier/src/enhancement/agent.rs) 的统一证据门禁（区分 `Manual`、`ExternalAgent`、`ExpertModel` 三种来源）：

1. **指纹校验（`fingerprint`）**：每个决策必须携带当前单元的结构指纹（[decisions.rs](../../server/modules/classifier/src/enhancement/review/decisions.rs)），提交时若结构已变则拒绝写入。已保存裁决的可复用性由语义证据单独判断。
2. **理由与证据必填**：自动化来源（Agent/模型）必须提供非空 `reason` 与合法的分类证据（指向真实存在的单元、方法或关联边）。
3. **方法级精准定位**：当只修正某个重载方法的层级时，必须提供唯一方法键（含参数类型）且目标角色必须指定 `component` 层级。
4. **锁与写入隔离**：只有 `review` 模块持有写入与锁定权限；人工锁定的裁决不会被后续自动扫描或普通建议覆盖。

## 4. 复核覆盖层的生效机制

静态扫描产物与复核裁决在 SQLite 中分开存储（[reviews.rs](../../server/modules/classifier/src/storage/reviews.rs)）：

- 每次扫描结束后，[overlay.rs](../../server/modules/classifier/src/enhancement/review/overlay.rs) 按指纹匹配将有效裁决叠加到单元与方法上，重算派生角色与受影响工程的链路视图。
- 仅证据或来源变化、主职责未变时，跳过链路重算以降低开销。
- 撤回某条裁决即可立即恢复静态规则结果，无需重新扫描全工程。

## 5. 回归观察点

- 验证源码方法签名修改后，旧复核条目计入 `staleDecisions`，按裁决来源分流。
- 验证 Agent 提交缺少 `fingerprint`、无有效证据或目标单元不存在的提案时，门禁返回结构化 `ReviewIssue` 拒绝写入。
- 验证全部 Agent 待办完成后，`needsAgent` 为 false 且 `recommendedAction` 为 `none`。人工待办仍然可见。

从仓库根目录执行 `cargo test --manifest-path server/Cargo.toml -p codial-app --test incremental_sync -- --nocapture` 可复现 12 个 Java 类的冷扫、复扫和单类修改。输出包含文件处理、调用绑定、分类、链路投影的微秒耗时以及序列化队列页的 UTF-8 字节数。耗时随环境变化，字节数只用于比较上下文体积，实际模型 Token 需另行测量。
