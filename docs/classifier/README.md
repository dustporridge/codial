# L1 专家模型分类系统（Classifier）

> 本文档目录定义 Codial 引入轻量级决策模型（以 `pplx-decider-flash` 为基准）提升 L1 类五分类（入口 / 核心 / 出口 / 数据体 / 支撑层）精度的完整开发规范。

## 1. 核心定位：规则的复核员，而非替代者

静态分析引擎在强框架特征（如 `@RestController` + 路由、`@Mapper` + SQL、`@Entity` + 表映射）上可以做到近 100% 确定、零成本；但在**无注解类、非规范命名、Python/TS/Go/Rust 等多语言动态结构、以及未覆盖的新框架**上，规则准确度明显下降。

引入专家模型的目标不是让每个类都跑一遍模型，而是构建**置信度驱动的按需二次判断闭环**：

```text
L0 纯客观提取 + 调用图构建 (server/engine)
        │
        ▼
  静态规则初判 + 规则置信度 (rule_confidence)
        │
        ├── rule_confidence ≥ T_skip（如 0.95，硬事实）
        │       └── 直接采纳（零模型开销）──→ 抽样 5% 送模型做规则审计
        │
        └── rule_confidence < T_skip 或 Unclassified
                │
                ▼  投影为 UnitClassifyInput v1（~250–500 tokens）
         专家模型 pplx-decider-flash（5 选 1 概率分布）
                │
                ├── 模型与规则一致 ──→ 采纳，置信度提升
                ├── 模型与规则分歧 且 model_confidence ≥ T_accept
                │       └── 采纳模型 + 记录分歧样本（规则改进与微调金矿）
                └── model_confidence < T_accept（或 Top-1/Top-2 接近）
                        └── 进入 SyncState 待复核队列 ──→ 大 Agent / 人工裁决
                                                              │
                                                              ▼
                                                  回流高质量标注集（数据飞轮）
```

## 2. 为什么选择 `pplx-decider-flash`

- **任务天然匹配**：4B 参数轻量级决策专用模型（基于 Qwen 架构蒸馏），原生支持 `choice` 多选模式并**直接输出 5 个类别的精确概率分布**，而非自由生成文本。
- **可控的精度/性能平衡**：原生概率分布天然支撑 `T_accept` 阈值与 Top-1/Top-2 边际差值（margin）分流，高置信自动落盘，低置信才惊动大 Agent。
- **本地可部署**：量化后可在本地 GPU 甚至 CPU 上运行；结合按需路由（仅 20%–35% 的类需要二次判断），对常规几百个类的工程几乎无感。

## 3. 文档导航

| 文档 | 内容 |
|---|---|
| [CodeUnit 拆分与特征规范](./CodeUnit拆分与特征规范.md) | `CodeUnit` 拆分前后对比、四块解耦结构、`UnitClassifyInput v1` 精确 Schema、下游迁移避坑清单 |
| [置信度路由与评测闭环](./置信度路由与评测闭环.md) | 规则置信度校准、阈值旋钮与路由矩阵、分歧记录、5% 抽样审计、评测指标与数据飞轮 |

## 4. 四阶段开发路线

| 阶段 | 目标 | 关键产出 | 验收标准 |
|---|---|---|---|
| **Phase 1：标准与评测基线** | 零破坏定死 `UnitClassifyInput v1`，建立评测集 | `server/domain` 特征结构 + JSONL 导出器 + 4 工程 zero-shot 评测报告 | 导出零标签泄漏；产出 5 类 Macro-F1 与混淆矩阵 |
| **Phase 2：补齐客观提取短板** | 补全跨语言关键信号 | `engine` 提取 `declaration_kind`、`FieldFact`（修饰符/注解/tag）、`attributes` 参数，升级 `PARSER_VERSION` | 评测集错分率下降，尤其 Data / Support 混淆显著减少 |
| **Phase 3：`CodeUnit` 正式拆分** | 代码层解耦 4 块职责，清理遗留冗余 | `#[serde(flatten)]` 拆分 `CodeUnit`；删除 `belong`；4 处下游消费从 `requests/tables` 迁到 `exitPoints` | 现有 `cargo test --workspace` 全绿，快照与前端零回归 |
| **Phase 4：置信度路由与闭环** | 接入按需二次判断与分歧审计 | 规则置信度校准表、模型推理适配器、`SyncState` 低置信队列、5% 抽样审计日志 | 仅 ≤35% 类触发模型，整体 L1 分类准确率显著高于纯规则 |
