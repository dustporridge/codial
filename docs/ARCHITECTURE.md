# Codial 当前工程实现总结与架构文档

> **最后核对** 2026-12-14。本文记录当前实现。标有“目标”或“待实现”的部分用于说明后续改动。
> 本文档基于当前仓库源码（`server/application/`、`clients/web/` 及根目录配置与脚本）整理，用于快速理解 **Codial** 的整体定位、模块职责、数据模型、扫描与分类流水线、协议暴露方式、Web 客户端实现及工程化现状。

---

## 1. 项目定位与整体架构

**Codial** 是一个面向多语言/跨端大型代码库的**工程理解内核与可视化分析工具**。它通过对工程源码和数据库结构的静态/快照分析，生成结构化、可被程序和 AI Agent 消费的工程事实（统一持久化至 `codial/codial.db` SQLite 分层表），再通过统一的协议注册表暴露给不同客户端（Web 画布、CLI、MCP Agent、未来 IDE 插件等）。

**首扫目标**是让用户在未接入 Agent 的情况下直接浏览工程业务模块。L0 提供源码与数据事实。L1 判定基础职责，L2 识别功能链路，L3 在工程内归纳模块。每层先静态计算，再选择是否单独调用 Agent 优化。Spring 与 Vue 3 已接通 L3 自动归纳、模块查询和工作台，见 [功能链路与业务模块](./dev/功能链路与业务模块.md)。

### 1.1 全 Rust 服务端目标与迁移状态

```text
clients/web (React + TypeScript)
        │ HTTP / SSE
        ▼
server/application (Rust) ─── SQLite
        ├── CLI、HTTP、MCP、工作区服务
        ├── 后续 ACP 与提案复核
        └── 进程内调用
                 ▼
server/engine (Rust library)
        └── 解析、分类、索引、关系分析
```

原生版以一个服务进程运行。客户端通过 Application 的公共接口访问数据，引擎通过 Rust 库接口提供计算能力。原生版的能力清单、启动和数据隔离说明见 [Rust 服务端](./dev/Rust服务端.md)。

## 2. 仓库目录与迁移

| 目录 | 职责 |
| --- | --- |
| `clients/web` | React 客户端和 npm 发行入口 |
| `server/application/rust` | 原生应用、CLI、HTTP、MCP、SQLite |
| `server/application/src/api` | 当前客户端契约与 SDK |
| `server/application/src` 下的其他目录 | 保留 TS 服务和旧分析实现供对照 |
| `server/engine/src` | Rust 分析库与兼容模式使用的 stdio 入口 |
| `tooling/client-kit` | 开发启动、构建及组装发行包 |
| `tests/native`、`tests/integration` | 分别验证原生版和兼容版 |

原生版仍在迁移中。下面第 3 至 6 节记录现有 TS 兼容版的数据模型和完整业务行为，作为迁移对照。第 7 节中的引擎进程协议仅适用于兼容版。

## 3. 核心数据模型（IR）与工作区持久化

### 3.1 技术栈无关的正交分类体系（`server/application/src/kernel/ir/index.ts`）

早期版本将层与载体混在同一个枚举中，当前实现拆分为两个正交维度，并统一前后端层名：

1. **`Category`（它是什么）**：
   - `component`：有行为的实现单元，占链路层位。
   - `data`：层间流动的数据载体（PO / DO / Entity / DTO / VO / BO / Request / Response），**不占层**。
   - `support`：横切支撑单元（工具类 / 配置 / AOP / 异常处理），**不占层**。
   - `unclassified` 表示证据不足或冲突。保留待复核原因，允许后续静态重算、人工或 Agent 修正。
2. **`Layer`（在链路的哪一格）**——前后端共用三层：
   - `entry`：入口层（后端 Controller / Router / MQ Listener / Scheduled / 前端路由表）。
   - `function` 表示功能层，包括后端业务服务与用例、前端页面及承担具体业务行为的方法。子组件、Hook 和 Store 依据实际职责分类。
   - `foundation`：基础层（访问外部资源的技术实现，细分 `foundationKind` 为 `storage` | `cache` | `mq` | `remote` | `sdk`；包含后端 Mapper / Repository / RedisClient / FeignClient 以及前端请求层 `api.ts`）。
3. **判定来源 `RoleSource`（可纠正性分级与权威排序 `ROLE_SOURCE_PRIORITY`）**：
   - `human`（60）与 `agent`（50）：人工与 Agent 二次确认覆盖，**静态分类管道全步骤严格保护，绝不覆写**；
   - `fact`（40）：框架强事实（路由注解 / 存储继承契约 / 出站契约 / 隐式入口 / 直接外部 IO），不可被低优先级规则推翻；
   - `structure`（35）：无命名猜测的客观代码结构事实（进程入口、异常/纯常量/枚举、事务控制边界、纯字段+访问器数据载体、无状态工具类）；
   - `graph`（25）：依赖拓扑、强边不动点传导、同工程继承/契约传播与全局拓扑形状（高扇入零出边下沉等）；
   - `framework-hint`（15）：`@Service` / `@Component` 等容器托管弱提示，可被 `fact` / `structure` / `graph` 更强证据替换；
   - （`name: 5` / `guess: 0` 仅作兼容枚举保留，已从分类管道中移除基于类名/文件名后缀的猜层规则）。
4. **方法级分类下沉（`MethodClassification`）**：
   - 最小判定单元从类下沉到方法（`unit.methodRoles`），状态分为 `resolved` | `provisional` | `unresolved` | `conflicted`。
   - 通过 `MethodVisibility`（`public` / `protected` / `private`，Python 以 `_` 前缀识别私有）和 `helper` 区分**核心方法**与**辅助方法**。
   - 辅助方法照常参与自身分类，但**不参与类级角色汇总投票**；类级角色由核心方法按 `METHOD_ROLE_WEIGHT`（`entry: 3`、`foundation: 3`、`function: 2`、`support: 1`）加权投票并生成 `roleSummary`。

### 3.2 核心实体模型

| 实体 | 说明 | 关键字段与标识格式 |
| :--- | :--- | :--- |
| **`CodeUnit`** | 代码单元（类/接口/模块/Vue或React文件） | `id` (`<projectId>:<stack>:<fqn>`)、`role`、`kind`、`methods`（含 `calls`、`visibility`、`internal`）、`fields`（含 `modifiers`）、`deps`（含 `via` 与 `final`）、`refs`、`touches`、`resourceUse`、`methodRoles`、`roleSummary`、`implementation`、`providers`、`tables`、`extraFiles` |
| **`Entry`** | 对外暴露的功能入口 | `id` (`<projectId>:<kind>:<key>`)、`kind` (`http` / `frontend-route` / `rpc` / `mq` / `schedule` / `cli` / `websocket` / `hook` / `other`)、`path`、`method`、`ownerUnitId`、`handler`、`counterparts` |
| **`Chain`** | 纵向实现链路 | `entryId`、`layers: ChainNode[]`、`entryMethod`、`methodEdges`、`data`（层间数据体）、`satellites: Peripheral[]`、`mounts: CrossCutMount[]`（`data` 流向边与 `support` 宿主挂载）、`counterparts` |
| **`FunctionalChain`** | 工程内的一项功能 | `projectId`、`anchorUnitId`、`anchorMethod`、`entries`、`foundations`、`tables`、`dataUnits`、`supportUnits`、`sourceChainIds`。多个入口可汇入同一功能 |
| **`MethodEdge`** | 全局方法级调用边 | `from` / `to` (`<unitId>#<methodName>` / 带 `@arity`)、`via` (`resolved` / `inferred` / `fallback`)、`confidence` (0.9 / 0.6 / 0.3)、`evidence` |
| **`Link`** | 单元级关系网 | `kind` (`http` / `table` / `code` / `project`)、`from`、`to`、`via`、`confidence`、`tableKey`、`note` |
| **`TaxonomyIndex`** | 多维度确定性粗分类 | 6 个维度：`cluster`（主维度，工程内链路聚类候选域）、`stack`、`module`、`layer`、`package`、`unclassified` |
| **`PlanModule` / `Domain`** | 业务模块规划及其领域视图 | 新规划使用 `projectId`、`chainIds`（主次归属）与 `members`。规划记录与提案分别保存。旧数据允许缺少所属工程 |
| **`TableSnapshot`** | 数据库物理表快照（来自 `tbls`） | `db`、`key`、`schema`、`columns`（类型/主键/非空/唯一/注释）、`relations`（外键） |
| **`Facts`** | 事实层顶层快照结构（存 `codial.db`） | 当前 `FACTS_VERSION = 4`，包含 `projects`、`modules`（由统一规划投影的只读视图）、`bindings`、`units`、`implSources`、`entries`、`chains`、`methodEdges`、`tables` |

### 3.3 工作区（一等抽象）与数据持久化布局

Codial 将**工作区目录**与**代码工程目录**分离（工作区只存元数据与产物，不复制源码，通过相对路径链接多个前后端/采集工程）：

- **全局级目录**（`~/.codial/`，可通过环境变量 `CODIAL_HOME` 覆盖）：
  - `workspaces.json`：已注册工作区列表、活跃工作区 ID 与排序顺序（`workspaceRegistry.ts`）。
  - `daemon.json`：本机运行的 HTTP 内核实例注册表（`pid`、`port`、`host`、`root`、`daemon.ts`）。
- **工作区目录**（`<workspace>/codial/`，见 `store/paths.ts`）：
  - `codial.db` 是运行时主存储，使用 `better-sqlite3` 和 WAL。现有表包含工程与扫描元数据（`projects`、`scan_runs`、`db_tables`）、基础事实（`units`、`unit_methods`、`unit_fields`、`method_edges`、`code_links`）、功能链路（`fchains`、`fchain_entries`、`fchain_units`、`fchain_tables`、`fchain_links`）和业务模块（`modules`、`module_fchains`、`module_links`、`module_tables`）。分类覆写、链路补丁、知识绑定和审计分别由 `overrides`、`chain_overrides`、`annotations`、`activity_logs` 等表承载。
  - `workspace.json`：工作区名称、关联工程列表 `projects[]`（含 `gitAnchor`）、数据库元数据 `databases[]`（不含密码）、模块路径配置（`config.ts`）。
  - `connections/<id>.json`：数据库密码或自定义 DSN 独立存储，权限收紧至 `0o600`（`connection/store.ts`）。
  - `db/<id>.json`：`tbls` 导出的数据库结构快照。
  - `requirements/`：以 Markdown + YAML frontmatter 管理的工程需求与 Agent 追加分析记录（`requirementStore.ts`）。
  - `docs/Codial/`（工作区根下）：`codial project` 命令派生的只读 Markdown 视图（`MODULES.md`、`STATUS.md`、`module/*.md`）。

---

## 4. 应用服务与现有 TS 分析实现

### 4.1 统一门面：`Codial`（`server/application/src/kernel/codial.ts`）

所有接入层（HTTP、MCP、CLI、进程内调用）均通过 `createCodial(workspaceDir)` 获取 `Codial` 实例，不直接调用内部零散模块。`Codial` 提供：
- **工作区与工程生命周期**：`listRegisteredWorkspaces`、`createWorkspace`、`registerWorkspace`、`renameWorkspace`、`unregisterWorkspace`、`reorderWorkspaces`、`init`、`addProject`、`removeProject`、`listWorkspaceProjects`。
- **扫描与事实读取**：`scan`、`facts`、`links`、`linksOf`、`listUnits`、`listModules`、`listBindings`、`status`、`search`。
- **数据库快照与驱动**：`drivers`、`connectionInfo`、`testConnection`、`saveConnection`、`saveDatabase`、`removeDatabase`、`snapshotDatabase`、`databaseSnapshot`、`tables`、`tblsStatus`。
- **视图与分类**：`taxonomy`、`taxonomyGroups`、`taxonomyGroup`、`listDomains`、`domainIndex`、`domainView`、`proposeDomains`、`applyDomains`、`unitDetail`、`relations`、`graph`、`context`。
- **协作、派生与原生交互**：`updateSemantics`、`confirmModule`、`mergeModules`、`splitModule`、`assignUnit`、`listRequirements`、`createRequirement`、`updateRequirement`、`appendAnalysis`、`project`、`check`、`listDirectories`、`pickDirectory`、`pickFile`。

### 4.2 多语言扫描与两阶段流水线（`server/application/src/kernel/scan/`）

`StackAdapter` 接口（`adapter.ts`）定义了统一适配器契约：`scan()`、`findEntries()`、`classifySatellite?()`、`extractRefs?()`、`extractParamTypes?()`。当前内置 5 个适配器（Phase 0 正则/词法版）：

| 适配器 | 文件 | 识别与抽取范围 |
| :--- | :--- | :--- |
| **Java / Spring** | `java.ts` + `java/*`（9 个子模块） | 类/接口/方法签名与可见性、`UnitSignals`（注解/方法注解/超类/修饰符/导入列表）、`@RestController` / `@Service` / `@Mapper` / `@FeignClient` 等注解、`@GetMapping` 等路由、字段/构造/参数注入 `deps`（记录 `final` 修饰符以区分 UML 组合/聚合）、方法体 `calls` 与实参、资源使用画像、Lombok 访问器与 MyBatis-Plus `BaseMapper` 继承方法合成 |
| **MyBatis XML** | `mybatis.ts` | `needsSymbolTable: true`，读取 `*Mapper.xml` / `.mapper.xml`，结合阶段 1 Java 符号表解析 `resultType` / `resultMap` 到表名与 statement 方法 |
| **Python / FastAPI** | `python.ts` + `python/*`（4 个子模块） | `@router.get/post/...`、`APIRouter`、`UnitSignals`（方法级装饰器/基类/导入/`__main__`/事务上下文）、Pydantic `BaseModel`、SQLAlchemy `DeclarativeBase`（排除 `*ServiceBase` 等业务基类）与 `__tablename__`、`async def`、`_` 私有方法、`Depends(...)` 与 `__init__` 注入 `deps`、相对导入与导入符号裸函数调用抽取、直接/持有资源检测；`links.ts` 与 `methodEdges.ts` 支持完整 FQN 与相对导入精确匹配；`mounts.ts` 支持嵌套泛型（如 `Result<List<T>>`）与联合类型拆包挂载 |
| **Vue** | `adapters/frontend/{vue,shared,methods}.ts` | 提取 Vue Router 路由、模板组件引用、部分交互处理方法及请求调用。结合 `taxonomy/vuePages.ts` 识别页面职责，未解析的动态关系需要保留证据 |
| **React / Next.js** | `react.ts` + `frontend.ts` | `.tsx` / `.jsx` 及 React 相关 `.ts`、`createBrowserRouter` / `<Route>` 路由表、Next.js App Router（`app/**/route.ts` / `page.tsx`）、出站 HTTP 请求与组件引用 |

**`scanWorkspace()`（`scan/index.ts`）完整执行流水线：**

```mermaid
flowchart TD
  S0["0. 并行扫描各工程（错误隔离，每工程最多记 20 条错误）"]
  S1a["阶段 1a: 优先扫描前端 client.ts 提取 baseUrl"]
  S1["阶段 1: 常规适配器扫描 (Java / Python / Vue / React) → 填充 SymbolTable"]
  S2["阶段 2: 依赖符号表的适配器扫描 (MyBatis XML)"]
  S3["阶段 3: adapter.findEntries() 抽取 RawEntry 合并至 CodeUnit.routes"]
  M1["合并同 ID 重复单元 + buildLinks() + mergeInterfaceImpls() + Provider 解析"]
  PC["createProfileContext() 自动激活通用 IO 与框架规则包"]
  P2["Step 2: applyStructuralClassification() 结构事实与强注解分类"]
  P3["Step 3: computeTouches() 计算类级外部资源触达画像"]
  P4["Step 4: applyRoleRefinement() 强依赖图不动点传播"]
  P5["Step 5: applyInheritanceRoles() 同工程继承与接口契约传播"]
  P6["Step 6: applyTopologyShapeRules() 高扇入工具 / 隐式入口 / 伪入口复核"]
  HM["matchHttpRoutes() 跨工程匹配 + buildEntries() 汇总全工作区入口"]
  MR["classifyMethods() + applyMethodClassification() 方法级分类与加权汇总"]
  UN["Step 7: settleUnclassified() 保留未决项"]
  ME["应用可选关系补丁 → buildMethodEdges() → buildChains() → 应用可选链路补丁 → foldImplsIntoInterfaces()"]

  S0 --> S1a --> S1 --> S2 --> S3 --> M1 --> PC --> P2 --> P3 --> P4 --> P5 --> P6 --> HM --> MR --> UN --> ME
```

### 4.3 规则包、分层静态分类与聚类引擎（`server/application/src/kernel/taxonomy/`）

- **通用引擎 + 可开关框架规则包（`profiles/`）**：静态分类引擎（`structure.ts`、`touches.ts`、`roles.ts`、`inheritance.ts`、`topologyShape.ts`、`methodRoles.ts`、`chains.ts`）通过 `ProfileContext` 消费已启用的规则，适配器仍负责解析具体语法与框架声明；`listProfiles()` 暴露全部内置规则包元信息，`detectProjectProfiles()` / `activateProfiles()` 支持按 `ProfileSelection`（`genericOnly` 关闭全部非通用框架增强，`enabled[id]` 单独开关如 `spring: false`）在 `config.profiles` 或单次 `scan({ profiles })` 中动态启用/停用规则包（见 [静态分类模块开发文档.md](./dev/静态分类模块开发文档.md)）：
  - `generic-io`（`generic: true`, `priority: 0`）：跨语言通用标准库/外部资源 IO 规则（Java / Python / Node / TS 的 JDBC、MyBatis、SQLAlchemy、Redis、Kafka/RabbitMQ、HttpClient/OkHttp/httpx/axios 等）。
  - `spring`（`priority: 10`）：`@RestController` / `@Controller` / `@Repository` / `@FeignClient` / `@Configuration` / `@Aspect` 等强事实注解，以及 `@Service` / `@Component` 容器弱提示（`framework-hint`）、`@Transactional` 事务边界和隐式入口注解（`@KafkaListener` / `@Scheduled` / `@EventListener`）。
  - `mybatis-plus`（`priority: 15`）：`@Mapper` 注解与 `BaseMapper` / `BaseMapperPlus` / `IService` 等存储契约识别。
  - `fastapi`（`priority: 10`）：FastAPI/Starlette 路由装饰器、`BaseModel`/`DeclarativeBase`、`Depends` 注入及 Celery/on_event 隐式入口与事务上下文。
  - `vue-react`（`priority: 10`）：前端 `axios` / `ofetch` / `ky` 等远端调用库与前端生态信号。
- **七步静态分类流水线**：依次执行结构与注解（`structure.ts`）、外部 IO 触达（`touches.ts`）、强依赖图不动点传播（`roles.ts`）、同工程继承传播（`inheritance.ts`）、全局拓扑形状复核（`topologyShape.ts`）、方法级分类与核心方法加权投票（`methodRoles.ts` + `helper.ts`），最终由 `unclassified.ts` 将仍无充分证据的单元结算为 `unclassified`，严格避免基于类名/文件名的猜测。
- **辅助方法识别（`helper.ts`）**：双信号判定 `core` vs `helper`——语法事实（`private` / Python `_` 前缀 + 无行为性注解，排除 `@SuppressWarnings`/`@Override` 等非行为注解）结合拓扑事实（仅被同类调用），同时强制保留入口 handler、有外部调用者的非私有方法以及接口契约方法为核心方法。
- **架构铁律检测（`architecture.ts`）**：维护跨语言 `IO_LIBRARIES` 清单与 `CORE_ZERO_IO_RULES`，检查纯计算层（如 `server/application/`）是否违规引入 IO 依赖。
- **现有候选域**（[`taxonomy/index.ts`](../server/application/src/kernel/taxonomy/index.ts) 与 [`domains.ts`](../server/application/src/kernel/taxonomy/domains.ts)）
  - `cluster` 按工程组织入口链 `Chain`，按共享功能或基础单元、共享表、表名前缀计算连通分量。公共依赖容易导致传递合并。共享表的合并循环还需按工程过滤索引，避免将其他工程的局部下标用于当前工程。该结果仅用作排查线索。
  - 其余 5 个正交证据维度：`stack`、`module`、`layer`（直接读取 `CodeUnit.role` 保证与事实层同源）、`package`、`unclassified`。

#### 从入口链到工程业务模块

1. **L2 现状**。[`buildFunctionalChains`](../server/application/src/analysis/graph/functionalChains.ts) 按功能方法汇聚入口，通过 `sourceChainIds` 回到原始路径。[Java 调用路径](../server/application/src/analysis/graph/javaFunctionalPaths.ts) 从入口方法出发，记录辅助方法、直接触达的基础单元和下一项独立功能。扫描时即写入功能间的调用边，不依赖模块规划。模块画布仅展示两端均在当前模块中的边。
2. **L3 归纳**。[analyzeModules](../server/application/src/analysis/planning/projectModules.ts) 从工程内功能链路生成自动模块、逐条归属依据、重扫差异和跨端 HTTP 关联。旧版入口链聚类仍供排查。
3. **存储与读取**。[模块物化](../server/application/src/kernel/db/database.ts) 在无规划时也会执行。SQLite 元数据 `module_analysis_v1` 保存可重建的结果，模块表和链路关联表支持下钻。[规划服务](../server/application/src/services/planningService.ts) 将可编辑规划和分析结果分开返回。已确认主归属优先，提案只在复核区预览。
4. **分层优化**。L1 修正可以触发受影响的 L2 和 L3 重算。L2 补丁保留原始边及证据，L3 调整只改变归属和模块关系。各层均可独立发起和撤销优化，失效引用提示复核。详见 [Agent 分类修正](./dev/Agent分类修正.md)。

### 4.4 数据库接入与 `tbls` 集成（`server/application/src/kernel/connection/`）

- 支持 8 种连接驱动（`profile.ts`）：`postgres`、`mysql`、`mariadb`、`sqlserver`、`sqlite`、`clickhouse`、`redshift`、`custom`。
- 通过外部二进制 `tbls`（按 连接配置 `tblsPath` → `CODIAL_TBLS_PATH` → `<workspace>/tbls/tbls.exe` → `PATH` 顺序定位）执行 `tbls out -t json --sort`，通过环境变量 `TBLS_DSN` 传入连接串避免命令行泄漏。
- 导出快照写入 `codial/db/<id>.json` 并通过 `normalizeTables()` 剥离默认 schema 前缀以对齐代码表名；数据库快照刷新与代码扫描是**两条独立链路**，互不阻塞。

### 4.5 视图计算引擎（`server/application/src/kernel/views/` & `domain/`）

- **关联视图 `buildRelations`（`views/relations.ts` + `views/relations/*`）**：
  - 支持以**任意实体**为中心：`entry:<id>`（入口）、`table:<key>` / `db:<key>`（表）、`<unitId>`（代码单元）、`<unitId>#<method>`（方法中心）。
  - **方法级双向 BFS（`methodPath.ts` & `methodView.ts`）**：同时向上游追踪入口、向下游追踪持久层/表；遇到 `UserContext` 等高扇入横切工具时触发**语义屏障**（`barrier`，只进不出防止图爆炸）；点击辅助方法时自动**重定向**至最上游核心调用者链路。
  - **恒定类合并去重与类内自引用（`mergeClasses.ts`）**：同一个类在链路上出现的多个方法合并为单一类框，通过 `active`（焦点）、`onChain`（链上涉及）、普通灰显（同文件邻居）三级区分；类内方法互调收拢为结构化 `selfRefs: { from, to }[]`。
  - **数据体与支撑层单框中心**：选中数据体时仅展示自身与字段列表（剥离 getter/setter 访问器）；选中支撑层时仅展示自身与业务方法。
  - **显示控制与属性字段投影**：同时支持传统 5 档 `RelationDetail`（`chain` / `flow` / `dense` / `class` / `full`）以及自由组合的 `DetailFlags` 位掩码（`nodeKind: 'method' | 'class'`、`data`、`support`、`methodEdges`、`helper`、`fields`），通过 `?detail=method|data|-support|...` 双向无损编解码；`views/relations/common.ts` 通过 `unitFieldsOf` 在保持数据体 `unit.fields` 的同时，为非数据体单元自动从类成员依赖 `unit.deps`（持有/字段注入/构造注入）投影属性字段。
  - **UML 六类标准关系推导（`deriveUmlEdges`）**：当处于类级形态时，基于 `refs`（继承/实现）、`implementation`（实现类 → 接口）与 `deps`（`via === '持有'` 且 `final` → `composition` 组合；非 `final` → `aggregation` 聚合；注入/参数 → `code` 依赖）输出 `extends` / `implements` / `composition` / `aggregation` / `association` / `code` 六类标准边及 `table` / `http` 边。
- **单元详情 `buildUnitDetail`（`unitDetail.ts`）**：汇总上下游 `Link`、引用解析、关联表及 **PO 字段 ↔ 数据库列自动对照**（`exact` / `normalized` / `suffix` / `loose` 四级匹配，标出 `codeOnly`、`dbOnly` 与 `typeMismatch`）。
- **其余视图**：`buildContext`（Agent 冷启动单模块上下文包）、`buildGraph`（模块依赖矩阵）、`runDriftRules`（`table.orphan`、`table.duplicate.primary`、`table.unclaimed`、`module.no.summary`、`module.no.paths`、`project.missing` 漂移规则）、`buildDomainView`（领域前后端+表三合一）、`renderViews`（Markdown 文档派生）。

---

## 5. `expose` 多方式接入层（`server/application/src/expose/`）

| 暴露方式 | 入口文件 | 核心机制与能力 |
| :--- | :--- | :--- |
| **① 进程内库** | `server/application/src/index.ts` | 导出 `createCodial`、`Codial`、全部 IR 类型及底层算法函数；构建为 `dist/index.js` (ESM) 与 `dist/index.cjs` (CJS)，通过构建期 `moduleDirPlugin` 分别注入 `import.meta.url` 与 `__dirname` 实现无警告双格式兼容。 |
| **② HTTP Server & Client SDK** | `server/application/src/expose/http/index.ts`<br>`server/application/src/api/{sdk,contracts}/index.ts` | 提供 `/api/*` 完整 REST 接口与 `GET /api/events` SSE 实时推送（`fs.watch` 监听工作区 `codial/` 产物变更，防抖通知前端静默刷新）；静态文件托管支持 `.wasm` 等 MIME 类型；无活跃工作区时返回安全空壳，facts 过期返回 `409 STALE_FACTS`。`CodialClient` 纯 `fetch` 零 Node 依赖，内置 `firstHealthy` / `discover` 实例探活。 |
| **③ MCP Server** | `server/application/src/expose/mcp/index.ts` | 基于 `@modelcontextprotocol/sdk` + `zod` 的 stdio 服务，支持会话内动态切换工作区，共注册 **37 个工具**：覆盖工作区/工程管理（`codial_workspaces`、`codial_workspace_use`、`codial_workspace_create`、`codial_project_add`、`codial_project_remove`）、上下文与事实读取（`codial_context`、`codial_status`、`codial_modules`、`codial_units`、`codial_unit_source`、`codial_search`、`codial_facts`、`codial_graph`、`codial_drift`、`codial_tables`、`codial_requirements`）、分类队列与单元/链路 Overlay（`codial_taxonomy`、`codial_group`、`codial_entries`、`codial_chains`、`codial_links`、`codial_classify_queue`、`codial_classify_explain`、`codial_classify_units`、`codial_classify_revert`、`codial_overlay_diff`、`codial_chain_propose`、`codial_chain_apply`、`codial_chain_revert`）、领域与模块规划（`codial_domains`、`codial_domain_view`、`codial_propose_domains`、`codial_apply_domains`、`codial_plan_get`、`codial_plan_propose`、`codial_plan_apply`）及重扫（`codial_scan`）。 |
| **④ CLI** | `server/application/src/expose/cli/index.ts`<br>`serve.ts` | 提供 `codial` 命令：工作区管理（`workspace list/add/create/remove/use`）、工程管理（`init`/`add-project`/`remove-project`）、分析（`scan`/`graph`/`context`/`project`/`check`/`status`/`search`）与服务启动（`serve`/`dev`/`mcp`），支持 `--port`、`--static`、`--no-static`、`--allow-root`。 |

---

## 6. 客户端实现与扩展机制（当前实现：`clients/web/`）

### 6.1 `clients/web` 架构与状态管理

`clients/web` 是目前仓库中完整实现的客户端与唯一 npm 发布包入口（`@dustporridge/codial`）：
- **通信与类型绑定**：`src/api/client.ts` 实例化 `new CodialClient({ url: '' })`（开发环境通过 Vite proxy 将 `/api` 转发到 `127.0.0.1:3780`；生产环境由内核静态托管同源访问），`src/api/types.ts` 直接从 `@dustporridge/codial-core/http/contract` re-export 类型。
- **全局状态流**：`src/state/provider.tsx` + `reducer.ts` 统一维护工作区列表、当前工作区、工程、数据库、快照、单元、入口、链路、关系边、表结构、粗分类、领域与 UI 折叠/视图状态，通过 `refresh()` 并发拉齐全部事实数据，并订阅 `EventSource('/api/events')` 在 MCP 或外部进程写入工作区产物后自动静默刷新。

### 6.2 界面视图与核心可视化实现

顶栏（`App.tsx`）集成工作区选择器（`WorkspacePicker`，支持新建、切换、移除及 HTML5 拖拽重排）、工程/数据库资源下拉管理（`ResourcePicker` + `ConnectionModal`）、日/夜主题切换（`data-theme` 持久化至 `localStorage('codial-theme')`，默认日间模式）、可关闭错误条（`.error-bar`）、规则包开关弹层（`规则包 ▾`，支持一键切换「仅基础通用」或单独开关 `spring` / `mybatis-plus` / `fastapi` / `vue-react` 并应用重扫）、工作区专属 MCP 配置弹层（`MCP ▾` + `mcpConfig.ts`，支持 `npx` / `npx.cmd` / `codial` 三种启动模式及一键复制 JSON）及全量重扫按钮。其中添加工程 `+` 直接调用系统原生目录选择框（`picker.ts` 支持 Windows 下 UTF-8 编码、按钮屏幕锚点 `PickAnchor` 就近定位、任务栏显示、置顶焦点激活与 `WinSta0\Default` 桌面会话预检）；当后端处于隔离桌面（如 `WinSta0\exebox-*`）或无头环境无法弹窗时快速报错，并在 `+` 下方自动展开单行路径输入兜底。主体收敛为**单主工作台**（`CombinedView`），按「工程分类（代码视角）→ 功能链路（能力视角）→ 业务模块（领域视角）」三层递进组织：

1. **工程分类与业务模块统一工作台（`CombinedView` = 可折叠左树 + 单主画布 + 右侧可折叠文档与详情边栏）**：
   - **工程目录**（`CombinedView.tsx` 和 [`projectModules.ts`](../clients/web/src/components/projectModules.ts)）每个工程下「业务模块」收敛为直接列出模块项，点击模块进入对应模块视图；下方「基础分类」保留五分类树形与方法级定位。
   - **唯一统一画布（`RelationCanvas.tsx` + `unifiedCanvasLayout.ts`）**：业务模块画布、跨工程画布与基础分类画布全部收敛为同一个 `RelationCanvas` 组件（移除独立的 `UnifiedModuleCanvas`、`ModuleMap`、顶部 `.wb-bar`、`.mx-related` 与 `.rp-head`，将 `.mx-crumbs` 合并至 `.cb-main-canvas` 顶部），共用 `libavoid` 正交避障路由、缩放平移与底部 `.rc-legend` 图例：
     - **L3 业务模块 Node & L2 功能链路 Node（Master-Detail 交互）**：业务模块总览中模块保持紧凑卡片（避免点击展开造成画布剧烈跳变）；**单击**模块或功能链路节点聚焦高亮其直接关联（其余元素虚化 `is-dimmed`），并在右侧 `.cb-right-sidebar` 展示模块包含的功能链路清单或链路分层明细（入口/核心功能/基础/支撑/数据体/表）与 `KnowledgeBindingSection` 绑定文档；**双击**模块进入该模块功能链路视图，**双击**功能链路下钻进入 L1 完整五类链路画布，`← 返回` 恢复上一层视口与位置；
     - **L1 基础分类 Node（统一五类节点，P18–P20）**：五种分类统一尺寸规格（`276px` 宽、`44px` 标题、`28px` 方法行、`220px` 可滚动方法容器）与角色圆点；默认「精简模式」仅展示核心方法（无核心方法的数据体/支撑类仅展示标题），支持全局切换「精简 / 完整」或单节点独立展开；完整模式按「选中核心方法 → 其调用的辅助方法（`├`/`└` 缩进）→ 其他链上核心及辅助方法 → 普通方法」4 级排序；
     - **滚动冲突与动态连线锚定**：鼠标位于可溢出方法容器内时滚轮滚动列表、位于空白区时缩放画布；`measureRowTops` 结合 `scrollTop` 实时钳位方法端口（可见方法连对应行、滚出可视区收敛至容器边缘），单击连线自动将对应方法滚入视野；
     - **基础分类与联动交互**：入口层与功能层展示对应功能链路，基础层聚焦直接关联的类与方法，支撑层与数据体保持单框中心直连视图；画布内单击节点高亮关联、双击节点/方法行反向定位左侧目录。
     - 工具栏保留缩放重置、布局方向（横向 / 纵向）及「**显示**」矩阵弹层（偏好持久化至 `localStorage('codial-canvas-display')`）：针对**入口层 / 功能层 / 基础层 / 支撑层 / 数据体**五种分类，主干三层默认保留节点，支撑层与数据体可直接不显示（单框中心节点豁免）；五类均可独立控制卡片内的**属性字段 / 方法列表 / 辅助方法**显隐，并提供「标准链路 / 仅类结构 / 全部展开」快捷预设。
     - **主题、节点与连线视觉体系**：日间模式采用白卡基调 + 左侧层色边框（夜间采用深色护眼卡），节点单击按自身所属层色整卡高亮；连线与 SVG 箭头颜色（`TONED_UML_MARKERS` + CSS 变量）以**主动依赖方所在层**为主体（`data`/`table` 被动端自动取主动代码端），并与线型（UML 实线、`code` 短虚线、`data` 点划线、`mount` 圆点线）严格正交。
     - **交互与联动高亮**：支持以鼠标光标为锚点的滚轮缩放与画布拖拽平移；支持 12px 透明命中热区的连线悬浮加粗发光置顶，单击连线同时高亮两端关联节点并淡化非关联元素；类框内区分中心方法（实心高亮）、链上涉及方法（次级高亮）、普通邻居（灰显）与辅助方法（淡显斜体），并通过 SVG 在框内绘制结构化类内自引用折返箭头（`selfRefs`）。
     - **节点合并与正交避障布线（`libavoidRouting.ts` + `edgeRouting.ts`）**：`layoutCanvas` 将同节点↔同数据体/同支撑节点的冗余或往返挂载收敛为单边并合并方法标签；连线路由异步调用 `@mr_mint/elkjs-libavoid`（`libavoid` WASM）实现避障与中间平行线段分离，配合端口按对端坐标发散与 `rowTops` 方法行对齐、`spreadEdgeLabels` 标签防碰撞，并保留 `edgeRouting.ts` 作为首帧/异常同步降级兜底；`vite.config.ts` 内置 `libavoidWasmPlugin` 在 dev/prod 下暴露 `libavoid.wasm`。
   - **右侧可折叠文档与详情边栏（`.cb-right-sidebar` + `KnowledgeBindingSection.tsx` + `UnitDetailPanel.tsx`）**：支持独立展开/折叠与“文档 / 详情”切换，支持对 `unit` / `module` / `chain` / `method` 四类对象绑定、预览和编辑功能文档，并在详情页展示方法签名、字段表、上下游引用及 PO↔数据库列对照结果。

### 6.3 多客户端接入

客户端通过 `api/sdk` 调用 HTTP API，也可以按照 `api/contracts` 自行适配。客户端不直接读取 SQLite 或启动分析进程。独立接入时可运行 `codial serve --no-static`，需要打包应用服务时参考 `clients/web/codial.client.mjs` 和 `tooling/client-kit`。

## 7. 开发、打包与验证

在仓库根目录安装依赖后，进入 `clients/web` 执行 `npm run dev`。需要连接现有服务时可用 `npm run dev:ui`，通过 `CODIAL_PORT` 指定端口。只启动服务时用 `npm run dev:server`。生产打包和平台差异见 [发布指南](./publishing.md)。

### 7.1 TS 兼容版的引擎进程

一次应用扫描复用一个引擎实例，结束或失败后释放。`server/application/src/engine/protocol` 定义按行传输的 JSON-RPC 消息，启动时检查版本。引擎标准输出只承载协议消息。

| 操作 | Rust 当前职责 | 应用侧保留 |
| --- | --- | --- |
| `engine.initialize` | 返回协议版本 | 版本检查、超时、进程回收 |
| `routes.match` | 根据规范化键匹配跨工程 HTTP 请求，保留重复命中与顺序 | 路由规范化、构建关系 |
| `files.fingerprints` | 读取修改时间和文件大小 | 按文件去重、分批调用和持久化 |

源码解析、分类、功能链路和模块归纳仍由 TS 执行。下一步按 Java/Spring、Vue 3 固定样例逐项迁移，比较符号、边、分类证据与扫描耗时。SQLite 暂由应用侧统一写入。

### 7.2 根目录验证命令

- `npm run typecheck` 和 `npm test` 检查应用及 Web。
- `npm run build:prod -w @dustporridge/codial` 后运行 `npm run test:integration`，验证发行包扫描、HTTP、SDK 和 Web 静态文件。
- 有 Rust 工具链时运行 `npm run engine:verify`。它强制启用 Rust，运行 Cargo 测试、生产构建、发行包联调与双实现对照。缺少二进制或握手失败会导致验证失败。

## 8. 当前实现边界与后续演进路线

### 8.1 当前实现边界
1. **扫描能力边界**。Java 和 Python 主要使用正则与词法分析，前端部分方法分析已使用 TypeScript AST。动态派发、反射与复杂泛型仍可能无法解析，应标明推断依据或保留未决项，允许人工或 Agent 复核。
2. **客户端落地范围**：仓库内目前仅实现 `clients/web/` 客户端；文档与注释中提到的 Cursor/VSCode 插件（如 `codial-cursor`）及 Electron 宿主属于通过 HTTP 契约对接的独立客户端形态，源码不在本仓库内。
3. **画布布局与路由依赖现状**：节点布局继续由 `RelationCanvas.tsx` 中的 `layoutCanvas()`（六区主干+挂载网格）承担；连线路由已通过 `libavoidRouting.ts` 正式接入 `@mr_mint/elkjs-libavoid`（`libavoid` WASM）并保留 `edgeRouting.ts` 作为同步降级兜底；`ModuleMap.tsx` 单独按需加载 `elkjs` 对工程内模块关系图做分层布局。
4. **早期模块编码细节**：`server/application/src/kernel/views/render.ts` 与 `server/application/src/kernel/views/check.ts` 内部部分早期字符串/注释存在字符编码占位符（`?`）残留。

### 8.2 后续性能与开发流工作台演进路线
1. **前端渲染策略（坚持 Web 架构，不盲目重写原生 App）**：
   - 工程内按「基础分类 → 功能链路 → 业务模块」组织结果。首屏从模块摘要进入，选择模块才展示内部功能链路，选择链路后加载局部实现图。
   - 后续面对超大图场景时，优先通过 **Web Worker 异步布线**、**视口裁剪（Viewport Culling）** 及必要时的 **Canvas 2D / WebGL 连线层**提速。
2. **应用服务与存储**
   TS 应用管理 SQLite 事务、复核与 Agent 提案。后续增量扫描需要验证文件新增、删除、引用变更时的失效范围。
3. **Rust 分析引擎**
   在原生引擎库内逐项迁移文件遍历、符号提取和分类，通过进程内接口交付结果。按冷启动、重复扫描、局部修改分别记录耗时、峰值内存和传输量，确认结果一致后再移除对应 TS 实现。
4. **跨工程工作台**
   - [跨工程画布](../clients/web/src/components/ModuleBoard.tsx) 按工程 ID 和模块 ID 引用模块，按工作区路径将布局保存到浏览器。接口连线支持双向定位，多目标标为候选。消息契约和跨设备布局同步仍待扩展。
