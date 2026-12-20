# CodeUnit 拆分与特征规范

> 本文档定义 `CodeUnit` 的内部解耦方案与专家模型标准输入契约 `UnitClassifyInput v1`，确保**训练与推理共用同一条投影管道**，彻底隔离规则结论与引擎噪声。

---

## 1. 拆分前：现状诊断

当前 `CodeUnit` 位于 `server/domain/src/analysis/facts.rs`，20 个字段全部平铺、全 `pub`，同时混杂了 4 类不同职责的数据：

1. **分类结论与客观事实混在一起（标签泄漏）**
   - `role`、`kind`、`signals.component`、`signals.function_method`、`signals.python.role_evidence`、`methods[].helper` 均为静态规则推断出的结论。
   - 若直接作为模型输入，模型会通过“抄旧规则答案”获得虚高离线分数，一旦换到新语言、新框架或无规则覆盖的工程就会失效。
2. **大量引擎内部态与历史冗余（废 Token）**
   - `methods[].calls` 包含每条调用点的 `line`、`local`、`argument_types`、`resolution`、`resolved_method_id`、`candidates`、`reason`、`trigger`，中等类即可膨胀至 2000–6000 tokens，严重稀释 4B 模型注意力。
   - `requests`、`tables` 在 `CodeUnit`、`Method`、`exit_points` 三处重复存储。
   - `source_hash`、`span`、`file_unit_count`、`bean_name`、`field_qualifiers`、`path_defaults`、`route_templates`、`reexports` 等仅用于引擎跨文件链接和增量缓存。
   - `CodeUnit.belong` 全仓 0 处读取，为历史遗留字段。
3. **缺少跨语言关键客观信号**
   - 缺少纯 `language` 字段（当前只有混杂框架的 `stack`，如 `vue`/`react`）。
   - 缺少 `declaration_kind`（当前仅有 `signals.interface: bool`，无法区分 `class / interface / struct / trait / enum / record / module / component`）。
   - `fields` 复用 `Parameter { name, type }`，丢失字段可见性、修饰符、注解与 struct tag（如 `@Autowired` vs `@Column`、Go `json:"..." db:"..."`）。
   - 缺少基于调用图的拓扑上下文（入度、出度、被引用为类型的次数、调用方跨包广度）。

**有利工程条件（已实测确认）**：
- `CodeUnit` 构造点全仓仅 `server/engine/src/scan.rs` 一处，重构改动面可控。
- 强类型字段访问集中在 `engine` crate；`application` 与 `infra` 主要通过 JSON 消费。
- SQLite 中 `file_facts` 缓存解析失败时会自动失效重扫，无需编写复杂数据库迁移脚本。

---

## 2. 拆分后：`CodeUnit` 四块解耦结构

正式拆分（Phase 3）时，使用 `#[serde(flatten)]` 将 `CodeUnit` 内部拆为 4 个职责正交的子结构体，保持对外 JSON 协议平滑兼容：

```rust
pub struct CodeUnit {
    #[serde(flatten)]
    pub identity: UnitIdentity,             // ① 身份与声明形态
    #[serde(flatten)]
    pub facts: UnitFacts,                   // ② 跨语言纯客观事实（零规则猜测）
    #[serde(flatten)]
    pub classification: UnitClassification, // ③ 分类结论（标签 Y）
    #[serde(flatten)]
    pub resolve_state: UnitResolveState,    // ④ 引擎解析与缓存私有态（模型不可见）
}
```

### 2.1 各块字段归属

| 子块 | 核心字段 | 说明 |
|---|---|---|
| **`UnitIdentity`** | `id`, `project_id`, `language`, `stack`, `file`, `fqn`, `symbol`, `declaration_kind`, `modifiers`, `doc` | 保留 `stack` 兼容现有视图与客户端；新增纯 `language` 与 `declaration_kind` |
| **`UnitFacts`** | `attributes`（含参数）, `super_types`, `imports`, `fields: Vec<FieldFact>`, `methods: Vec<MethodFact>`, `entry_points`, `exit_points` | 纯 AST 客观事实。`FieldFact` 独立携带 `visibility / modifiers / attributes / tags`；`MethodFact` 不含 `helper` 与 `calls` 明细 |
| **`UnitClassification`** | `role`, `kind`, `source`, `rule_confidence`, `model_confidence`, `probs` | `source` 取值：`rule \| model \| agent \| human`；`probs` 记录 5 类完整概率分布 |
| **`UnitResolveState`** | `source_hash`, `span`, `method_calls: BTreeMap<String, Vec<Call>>`, `referenced_symbols`, `framework_ext` | 引擎链接与增量缓存专用。`method_calls` 按 `method.key()` 保留调用归属，不展平丢归属 |

### 2.2 原 `Signals` 22 个字段去向分类

- **进入 `UnitFacts`**：`annotations`（升级为带参 `attributes`）、`super_types`、`imports`、`entity_types`。
- **进入 `UnitResolveState.framework_ext`**：`bean_name`、`field_qualifiers`、`router_mounts`、`path_defaults`、`route_templates`、`service_contracts`、`foundation_calls`、`reexports`、`rendered`、`setup_calls`、`server_port`、`proxy_ports`、`file_unit_count`、`frontend`、`python`（剔除 `role_evidence`）。
- **移出事实层（禁止进入模型输入）**：`component`、`function_method`、`python.role_evidence`（降级为规则证据或直接删除）。

---

## 3. 专家模型标准契约：`UnitClassifyInput v1`

无论处于**离线训练/评测**还是**在线推理**，专家模型只接收 `UnitClassifyInput`（约 250–500 tokens/类），由纯函数 `project_classify_input(unit, graph)` 生成：

```json
{
  "schemaVersion": "unit-classify-v1",
  "identity": {
    "id": "java:backend:com.attribution.auth.controller.AuthController",
    "projectId": "backend",
    "language": "java",
    "file": "attribution-auth/src/main/java/.../AuthController.java",
    "fqn": "com.attribution.auth.controller.AuthController",
    "symbol": "AuthController",
    "declarationKind": "class",
    "modifiers": ["public"],
    "doc": "认证与登录接口控制器"
  },
  "facts": {
    "attributes": [
      { "name": "RestController", "args": [] },
      { "name": "RequestMapping", "args": ["/api/auth"] }
    ],
    "superTypes": [],
    "imports": ["AuthService", "LoginRequest", "LoginResp", "Result"],
    "fields": [
      {
        "name": "authService",
        "type": "AuthService",
        "visibility": "private",
        "modifiers": ["final"],
        "attributes": ["Autowired"]
      }
    ],
    "methods": [
      {
        "name": "login",
        "visibility": "public",
        "modifiers": [],
        "attributes": [{ "name": "PostMapping", "args": ["/login"] }],
        "params": [{ "name": "req", "type": "LoginRequest" }],
        "returns": "Result<LoginResp>",
        "lines": 12,
        "branches": 1
      }
    ],
    "stats": {
      "fieldCount": 1,
      "methodCount": 5,
      "publicMethodRatio": 1.0,
      "avgMethodLines": 14.2
    },
    "entryPoints": [
      { "kind": "http", "operation": "POST", "target": "/api/auth/login", "handler": "login" }
    ],
    "exitPoints": []
  },
  "graphContext": {
    "inDegree": 0,
    "outDegree": 2,
    "typeRefCount": 0,
    "callerPackages": 0,
    "callerSamples": [],
    "calleeSamples": ["AuthService", "CaptchaService"]
  }
}
```

### 3.1 防泄漏红线（强制约束）

1. **严禁出现任何规则或人工标签字段**：`role`、`kind`、`belong`、`helper`、`roleEvidence`、`component`、`functionMethod`。
2. **第一版 `graphContext` 不包含 `minHopsFromEntry` / `minHopsToExit`**：避免在计算跳数时隐式依赖旧规则的 `Entry`/`Foundation` 分类结论。
3. **`callerSamples` / `calleeSamples` 仅放类名/符号名**：严禁附带邻居节点的 `role` 或 `kind`。

### 3.2 训练与评测 JSONL 样本格式

每行一条 JSON，将输入 `X`、监督标签 `Y`、以及审计元信息严格分字段存放：

```json
{
  "input": { "...UnitClassifyInput v1..." },
  "label": "entry",
  "meta": {
    "labelSource": "human | agent | rule",
    "ruleRole": "entry",
    "ruleSource": "fact",
    "ruleConfidence": 0.99
  }
}
```

> 评测脚本只能读取 `input` 送入模型，用 `label` 计算指标；`meta` 仅用于按规则档位做分层误差分析与置信度校准。

---

## 4. 正式拆分 `CodeUnit` 时的下游避坑清单

由于 `server/application` 大量使用动态 `serde_json::Value` 索引字段，Phase 3 清理 `requests`/`tables` 冗余时，**必须同步修改以下 4 处**（否则编译通过但运行时静默为空）：

1. `server/application/src/analysis/digest.rs`：类与方法摘要目前直接读取 `m["tables"]` 与 `m["requests"]`，需改为从 `unit["exitPoints"]` 按 `method` 聚合。
2. `server/application/src/analysis/enhancement.rs`：表/资源增强目前读取 `target["tables"]` 与 `m["tables"]`，需改读 `exitPoints`。
3. `server/application/src/analysis/responsibilities.rs`：方法职责判断读取 `m["tables"]` 与 `m["requests"]`，需改读 `exitPoints`。
4. `server/domain/src/review.rs`：`fingerprint()` 当前将 `"requests"`、`"tables"` 纳入指纹哈希键；迁移到 `"exitPoints"` 时需同步评估已有 Review 的指纹兼容性。
