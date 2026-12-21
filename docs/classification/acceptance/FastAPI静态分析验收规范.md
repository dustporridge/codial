# FastAPI 静态分析验收规范

参考工程为 `D:/codes/version2/Attribution_Analysis/quantor`。目标是在关闭 Agent、模型和历史裁决时，能从 HTTP 或已确认的任务入口追到 Python 函数、类方法、注册机制与资源操作。以下为验收要求。配套阅读 [Vue 3](Vue3静态分析验收规范.md) 和 [Spring](Spring静态分析验收规范.md)。

## 1. 先明确统计对象

v18 本地原始快照共 408 个代码单元，入口 11、数据体 43、未分类 354。核心、出口、支撑均为零。未分类单元来自 219 个文件。下表仅拆解这 354 个单元。

| 单元 | 数量 | 应如何处理 |
| --- | ---: | --- |
| 有函数的模块 | 131 | 顶层函数独立索引，按实际调用行为判断职责 |
| 无函数的模块 | 88 | 检查顶层执行、注册、常量、导出及类声明。纯命名空间只留事实索引 |
| 有方法的类 | 94 | 提取构造注入、实例字段、继承、调用和方法职责 |
| 无方法的类 | 41 | 其中 40 个带字段，检查 ORM、协议、配置、Mixin 与数据模型 |

无函数模块中，53 个与类声明同文件，34 个是无函数的 __init__.py。这两项不能直接相加或直接从分母扣除。模块可能在顶层执行装配。一个文件含两个类和一个独立函数时，保留模块、两个类和每个函数的唯一归属，不能把类方法重复计入模块。

用户应能分开查看源码文件数、声明数量、可分类单元数、折叠容器数和未分类原因。测试、迁移、工具脚本需要结合构建配置、导入与执行方式区分。保留可执行脚本的独立入口。

## 2. 正向样例：中断物化任务

文件相对于 `quantor/src/`。这是一个顶层函数承担业务核心、多个异步函数协作的样例。不存在必须找到 Service 类的前提。

| 源码位置 | 期望提取的事实 |
| --- | --- |
| `main.py:345` | application.include_router(materialize_tasks.router) 实际挂载路由，解析模块别名 |
| `common/config.py`、`context/materialize/api/router/tasks.py:125–140` | API_V1_PREFIX 默认 /api，APIRouter 增加 /quant，POST 装饰器增加 /refs/tasks/{task_id}/cancel |
| `context/materialize/api/router/tasks.py` | cancel_materialize_task 接收 task_id，等待 task_service.cancel_task，失败分支抛出 TaskNotFound |
| `context/materialize/task/service.py:34,448–488` | cancel_task 获取 Redis、读取任务状态、根据状态分支、写中断标志、调用审计、更新任务状态 |
| `context/materialize/task/audit.py:53–61` | run_repo 是 audit 的导入别名。mark_cancel_requested 在 session_scope(DB_QUANT) 内调用仓储并提交 |
| `context/materialize/repo/repository/ref_run_repo.py:119–140` | 另一个同名函数接收 session 和 task_id，查询 ORM 对象，存在且未进入终态时修改 cancel_requested |
| `common/repo/models/ref_run.py` | RefMaterializeRunDB 映射到表 ref_materialize_run |

预期链路以默认配置为例。

```text
POST /api/quant/refs/tasks/{task_id}/cancel
  → tasks.cancel_materialize_task                  入口
    → task.service.cancel_task                     核心
      ├─ get_task_state                            读取状态
      ├─ redis.set                                 缓存出口，带过期时间
      ├─ task.audit.mark_cancel_requested          审计封装
      │   ├─ ref_run_repo.mark_cancel_requested    数据库出口
      │   │   ├─ SELECT ref_materialize_run
      │   │   └─ 条件修改 cancel_requested
      │   └─ session.commit                        事务提交
      └─ redis.hset                                缓存出口
```

以上表示可能路径。应保留提前返回、异常处理和条件写入。两个同名函数的完整声明 ID 必须不同。service.py 中对审计函数的两个调用位置分别保留，拓扑上允许聚合为一条边。ORM 属性写入是潜在更新，不能声称每次请求都已执行 UPDATE。写入取消标记也不能证明后台任务已经停止。

跨工程匹配时，Spring 的 taskId 与 FastAPI 的 task_id 是同一位置的路径参数。保留原始模板，匹配时按 HTTP 方法、目标服务、路径段与占位符位置核对。配置值不可确定时同时给出默认值和不确定原因。

## 3. 静态分析能力要求

### Python 声明与绑定

- 建立包、模块、类、嵌套函数、方法、参数、局部变量的作用域。支持相对导入、包重导出、别名、同名遮蔽与延迟类型标注。
- 解析 self、cls、构造参数、实例字段、类型注解、可确定的工厂返回值。遇到多个可能类型保留候选。识别继承覆盖，多继承无法可靠线性化时不强选。
- 区分 async 函数调用、await、任务创建、回调注册和实际执行。区分模块初始化、类定义期和请求执行期。
- 每个调用点提供文件、行号、所属方法、接收者、确定目标或候选、未解析原因。外部库调用可确认资源操作时，无需伪造本地实现。

### FastAPI 与框架注册

- 组合应用挂载、嵌套 include_router、APIRouter 前缀及方法路径。未挂载路由只列声明。多次挂载按实际前缀分别生成入口。
- 识别 Depends、Annotated、依赖提供者、嵌套依赖以及 yield 清理阶段。依赖注入边和函数体的显式调用分开。动态覆盖保留不确定性。
- 本地未分类样本中存在 26 个 @register_indicator、4 个 @register_operator、3 个 @register_materializer。追踪装饰器实现、注册表写入、键、读取点和统一调用协议。装饰器名称只用于定位样本。
- 以 `context/materialize/service/materializers/ref_affinity_materializer.py` 为反例入口。证明注册成功只能建立注册关系。若运行时按请求参数选实现，返回可行候选，不能把所有已注册实现都记为执行过。

### 五类角色与资源

| 角色 | 判定依据 |
| --- | --- |
| 入口 | 已挂载的 HTTP 处理器、可追溯的任务消费与调度回调 |
| 核心 | 状态推进、计算、分支决策、业务编排。模块函数和类方法同等参与 |
| 出口 | SQLAlchemy Session、Redis 客户端、HTTP 客户端、消息、文件或已验证的第三方 SDK 调用。保留操作及资源模板 |
| 数据体 | BaseModel、TypedDict、dataclass、SQLAlchemy 映射及间接基类。沿 QuantBase 等继承链验证实际映射，区分抽象基类和表实体 |
| 支撑 | 通用适配、序列化、日志、协议和复用工具。依据实现和调用上下文，不能把所有未知函数直接归为支撑 |

cancel_task 的主职责可以是核心，同时包含 Redis 出口点。模块主分类不能抹掉函数级职责和资源证据。单纯拥有字段或继承某个名称带 Base 的类都不足以判定数据体。

## 4. 最小验收集

| 变更 | 必须观察到的结果 |
| --- | --- |
| 修改 run_repo 别名并同步调用 | 仍绑定 audit，不会跳过它直连仓储 |
| 取消路由挂载 | 声明与内部调用保留，外部可达入口消失 |
| 更改 API_V1_PREFIX | 新路由和匹配结果生效，旧前缀不残留 |
| 更改 ORM 表名 | 出口资源更新，方法归属不变 |
| 增加同名函数或未知首基类 | 不串到无关模块或任意后续基类 |
| 删除调用但保留 import | 仍有导入关系，原调用点消失 |
| 仅增加纯重导出文件 | 保留符号路径，不新增虚假业务功能 |

每项对照冷扫、缓存复扫和单文件增量结果。正例逐跳核对声明、注册、调用、表及缓存操作。反例中错误确定边必须为零。全工程另报外部依赖、动态分派、语法异常与真正漏解析项。验收不能依赖 Agent 补齐已知静态事实，也不要求把无法证明的关系强行归类。

## v19 交叉验证记录

原始扫描 408 个单元，入口 11、核心 68、出口 2、数据体 69、支撑 20、未分类 238，语法诊断 1 条。通过任务中断样本核对了两层同名审计函数、Redis HGETALL、SET、HSET 和 ref_materialize_run 的 SELECT。资源点与单元主角色分别统计。已识别返回装饰器把实例存入字典的注册模式，注册不产生方法调用边。纯命名空间当前标记 namespaceOnly 并归入支撑，尚未从界面分母折叠。动态分派、事务提交与条件属性更新的精细建模仍待补齐。

复现命令和目录职责见 [Engine 维护指南](../../../server/engine/README.md)。样本测试不读取历史裁决。未分类数是覆盖指标，不能代替准确率。

## v20 未分类专项复核

同一 quantor 目录冷扫，未使用 Agent 或历史裁决。原 238 个未分类单元包含 72 个无顶层函数的模块、102 个有函数的模块、51 个有方法的类和 13 个无方法的类。模块和类可来自同一文件。

| 原未分类单元命中的证据 | 新主角色 | 数量 |
| --- | --- | ---: |
| 导入、静态导出清单、声明和简单常量等 | 支撑 | 66 |
| 主程序守卫内存在直接调用 | 入口 | 27 |
| 类型明确的数据库会话及执行调用等 | 出口 | 20 |
| 内建异常继承链 | 支撑 | 13 |
| 注册且有自身行为或单继承行为 | 核心 | 8 |
| 同步或异步上下文管理协议，无其他公开方法 | 支撑 | 7 |
| 声明式 ORM 基类 | 支撑 | 3 |
| 注册工厂 | 支撑 | 2 |
| 数据模型继承 | 数据体 | 1 |

合计新增 147 个分类。另有 15 个核心单元因脚本启动职责调整为入口。408 个单元中入口 53（路由 11、脚本 42）、核心 61、出口 22、支撑 111、数据体 70、未分类 91。脚本仅对唯一匹配的本地函数生成 script 触发点，不计入 HTTP 接口。导出容器不生成业务功能。SQL 查询变量必须能追溯到稳定赋值才展开，类型确定但语句动态时只记执行操作，不猜测表名。

剩余 91 个单元包含 53 个有函数的模块、28 个有方法的类、6 个无函数的模块和 4 个无方法的类。用 Python AST 按以下顺序互斥抽查特征，特征不直接决定分类。

- 10 个有断言，可能是测试或防御性检查。
- 7 个有 execute 调用，需进一步解析上下文管理器返回值、连接来源和实例属性类型。
- 3 个有 yield，需区分依赖注入、资源生命周期与普通生成器。
- 61 个其他有行为单元，包含计算逻辑、动态分派、辅助函数和替身实现。优先补齐调用方和被调用方证据。
- 9 个无方法单元涉及动态初始化、类型别名或字段声明，另有 1 个文件存在语法诊断。

以上为覆盖统计，没有人工逐项标注的准确率。复现见 [Engine 维护指南](../../../server/engine/README.md) 的 Python 角色审计。

## v21 原 91 个未分类单元交叉验证

同一目录扫描 408 个单元。入口 53、核心 61、出口 28、支撑 113、数据体 70、未分类 83。没有按文件名、目录名或业务符号增加规则。以下样例只作为验收数据。

| 样本 | 证据 | 判定 |
| --- | --- | --- |
| 四个 _probe 模块（cols、dates、sc、schema） | 导入的 session_scope 具有 asynccontextmanager 装饰器、yield 和 AsyncIterator[AsyncSession] 注解，块内执行 SQL | 出口 |
| probe_sector_gap、probe_stk123_state | create_async_engine 来源确定，按每个 connect 块单独追踪连接与 execute | 出口 |
| materialize 与 quant 的 API dependencies 模块 | 路由 Depends 绑定到唯一的提供者，模块中方法只返回现有对象 | 支撑 |
| apply_config | execute 的接收者来自未标注参数，尚未跨实参追踪到 asyncpg 工厂 | 保留未分类 |

Python ast 对原 91 个单元独立核对。90 个可解析单元直接声明的顶层函数或类方法数逐单元一致，共 332 个。check_model_drift.py 有语法诊断。本轮没有人工逐条确认调用目标。引擎记录已解析 348 个调用点，候选 3 个，未解析 1024 个。外部库、内建函数和动态分派都可能落入未解析，不能将这些数据直接当作项目内调用的召回率。

剩余 83 个单元包括 45 个有函数模块、28 个有方法类、6 个无函数模块和 4 个无方法类。其中 3 个有测试框架信号，只在审计中标记，仍纳入原始分母。后续优先核验跨参数类型传递、非注解工厂返回路径和动态实现绑定。禁止根据调用名、断言、无分支或方法短小直接确定单元角色。

回归用例见 engine/tests/framework_evidence.rs 和 application/src/analysis/responsibilities.rs，覆盖返回类型同名冲突、工厂变更复扫、非上下文生成器、不同块复用变量、接收者重赋值、抽象候选、注入关系、资源职责及孤立辅助提示。
