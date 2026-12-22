# FastAPI 静态分析验收规范

参考工程为 `Attribution_Analysis/quantor`。目标是在关闭 Agent、模型和历史裁决时，能从 HTTP 或已确认的任务入口追到 Python 函数、类方法、注册机制与资源操作。以下为验收要求。配套阅读 [Vue 3](Vue3静态分析验收规范.md) 和 [Spring](Spring静态分析验收规范.md)。

## 1. 先明确统计对象

先区分模块、类、函数与类方法。不能把代码单元总数当作类的数量，也不能从未分类率推算调用关系的准确度。

| 单元 | 验收要点 |
| --- | --- |
| 有函数的模块 | 顶层函数独立索引，按实际调用行为判断职责 |
| 无函数的模块 | 检查顶层执行、注册、常量、导出及类声明，避免为纯命名空间制造功能 |
| 有方法的类 | 提取构造注入、实例字段、继承、调用和方法职责 |
| 无方法的类 | 检查字段、ORM、协议、配置、Mixin 与数据模型 |

一个文件含两个类和一个独立函数时，保留模块、两个类和每个函数的唯一归属，不能把类方法重复计入模块。`__init__.py` 也可能在顶层执行装配。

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

## 5. 接收者与依赖反例

以下名称仅用于定位样本。判断应依赖导入来源、返回类型、作用域和真实调用。

| 样本 | 证据 | 判定 |
| --- | --- | --- |
| 四个 _probe 模块（cols、dates、sc、schema） | 导入的 session_scope 具有 asynccontextmanager 装饰器、yield 和 AsyncIterator[AsyncSession] 注解，块内执行 SQL | 出口 |
| probe_sector_gap、probe_stk123_state | create_async_engine 来源确定，按每个 connect 块单独追踪连接与 execute | 出口 |
| materialize 与 quant 的 API dependencies 模块 | 路由 Depends 绑定到唯一的提供者，模块中方法只返回现有对象 | 支撑 |
| apply_config | 若 execute 的接收者来自未标注参数，且无工厂或实参来源证据 | 保留未分类 |

对照 [Python 框架证据测试](../../../server/modules/classifier/engine/tests/framework_evidence.rs)，覆盖工厂替换、跨块同名变量、重赋值、非上下文生成器和多实现歧义。外部库、内建函数与动态分派单独统计。

## 复现与判读

参考根目录由 `CODIAL_REFERENCE_ROOT` 指定。工程快照和冷扫、复扫命令统一见[模块边界与回归验收](../模块边界与回归验收.md)。上文列出应核对的行为，快照一致仅表示给定输入未出现差异。
