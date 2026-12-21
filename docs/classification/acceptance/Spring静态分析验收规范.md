# Spring 静态分析验收规范

参考工程为 `D:/codes/version2/Attribution_Analysis/backend`。本文定义关闭 Agent、不加载历史裁决和人工覆盖时的目标。下文的预期结果是验收条件，不能当作已全部通过的测试报告。配套阅读 [Vue 3](Vue3静态分析验收规范.md) 和 [FastAPI](FastAPI静态分析验收规范.md)。

**验收目标**　给定一个 HTTP 入口，能准确回答由哪个方法处理、注入了哪个声明类型、哪些实现可能执行、每一步访问什么外部资源。即使核心层归属尚有争议，用户仍能追到源码调用点。

## 1. 用中断物化任务验证完整链路

以下文件相对于 `attribution-quant/src/main/java/com/attribution/quant/`。行号用于定位本次样本，长期测试按签名与注解查找。

| 源码位置 | 必须恢复的事实 | 初始角色 |
| --- | --- | --- |
| `controller/QuantRefController.java:50,124–127` | 类级和方法级映射组成 POST /api/quant/refs/tasks/{taskId}/cancel。路径变量流向 quantRefService.cancelTask | 入口 |
| `service/QuantRefService.java:79` | 声明 cancelTask(String)，保留接口 ID、签名、调用方 | 接口契约，挂在实现旁展示 |
| `service/impl/QuantRefServiceImpl.java:185–193` | @Service 实现上述接口。先校验 taskId，向 quantCall.invoke 传入 lambda，再处理返回数据和异常 | 核心 |
| `service/support/QuantCall.java` | invoke 接收 Supplier，内部通过 call.get() 执行回调 | 支撑候选 |
| `client/QuantClient.java:24–27,163–164` | @FeignClient 的目标服务名为 quantor，cancelMaterializeTask 发起 POST 请求，taskId 绑定到路径变量 | 出口 |

期望从入口查看如下结构，括号中是边的含义。

```text
QuantRefController.cancelTask
  → QuantRefService.cancelTask                    （声明调用）
    ↳ QuantRefServiceImpl.cancelTask              （注入绑定）
      ├─ validateTaskId                           （本类调用）
      └─ QuantCall.invoke                         （传入 Supplier）
           ↳ call.get → lambda                    （回调执行）
                → QuantClient.cancelMaterializeTask
                    → POST quantor /api/quant/refs/tasks/{taskId}/cancel
```

同一个路径在本工程出现两次。Controller 提供 API，Feign 消费下游 API。工作台应得到 frontend → backend → quantor 两跳。禁止按路径相等连回 backend 自身。Feign 的 URL 使用配置占位符，默认值为 http://localhost:8002。记录配置来源和默认值，无法确认有效配置时不声称已知真实部署地址。

**证据边界**　lambda 内的调用点、lambda 作为参数传入、Supplier 被执行分别建模。若只能解析前两项，保留前两项并标记回调执行待解析。不能把传参直接画成无条件执行，也不能把同一 invoke 的其他调用者引入本功能。

## 2. 全工程必须覆盖的静态能力

| 层次 | 必须实现的内容 | 不得发生的误判 |
| --- | --- | --- |
| 声明 | Maven 模块、包、导入、顶层及嵌套类型、接口、枚举、record、构造器、重载、泛型参数、字段、源码范围。Lombok 推导成员单独标记 | 同名不同包合并，重载按声明顺序选第一个 |
| 绑定 | 解析作用域、参数及字段类型、继承和接口实现。记录构造器、字段注入、Qualifier、Resource、Primary 与条件配置 | 多实现缺少依据时生成唯一实现边 |
| 入口 | MVC、组合映射、定时任务、消息与事件监听，保留触发方式 | Feign 和 HTTP Exchange 客户端方法重复登记为入口 |
| 出口 | MyBatis XML 与 Mapper 方法、SQL 注解、JPA、Feign、HTTP、Redis、消息发送。记录调用方法、操作、资源、行号 | 把仓库拥有的全部表或客户端全部接口放入每条功能 |
| 路径 | 区分引用、调用、声明绑定、代理和异步边。保留重复调用点及递归，展示时可去重 | 仅注入但未调用的字段生成执行边 |

## 3. 五类角色如何判定

- **入口**依据实际注册的处理方法。Controller 中的私有工具方法不会自动成为入口。
- **核心**综合服务注册、事务边界、业务状态变更、多个步骤的编排。@Component 只证明容器管理，不能独自决定层级。
- **出口**依据直接执行的资源操作或可验证的客户端契约。调用 Feign 的业务方法仍可作为核心。
- **数据体**依据持久化映射、序列化、字段与构造结构。带行为的实体保留业务方法，不因含字段就丢失行为。
- **支撑**依据转换、校验、拦截、切面、TypeHandler 等实现契约及方法体。处理权限、扣费等业务规则的方法需单独判断重要性。

接口本身保留在事实图。多个实现角色一致时可对齐展示，分歧时保留接口和候选。测试源码结合构建源码集与测试注解另计。拒绝按 Service、Impl、Util 等后缀直接裁决。

## 4. 如何验收

v18 本地原始快照有 408 个单元、81 个未分类，其中 22 个是有实现绑定的接口，14 个来自测试源码路径。两类按 ID 去重统计。界面显示的 386 / 56 需用实际筛选及裁决逐项核对。报告分列原始、生产、可分类、已折叠、未确定及被覆盖的 ID 集合。

| 修改样例 | 预期变化 |
| --- | --- |
| 增加第二个同签名实现 | 保留声明与候选，除非有明确绑定证据 |
| 添加限定符再删除 | 只选匹配实现，删除后恢复多候选 |
| 删除 cancelTask 的 Feign 调用，保留注入字段 | 类引用仍在，本功能不再触达该出口 |
| 把实现类改名并同步修正引用 | 忽略 ID 改名后，链路结构不变 |
| 将桥接方法改为支撑或未分类 | 确定的调用点、下游出口和入口注册保持不变 |

每项都比较冷扫和缓存复扫。上述样例要求声明、目标签名、边类型及出口一一命中，禁止边为零。全工程分别报告解析异常、声明覆盖、误连、漏连和候选，不能用未分类比例代替准确率。

## v19 交叉验证记录

原始扫描 408 个单元，75 个未分类，语法诊断 0 条。已复核 Controller → 实现方法 → Feign 的确定调用及 POST 模板，标记 lambda 内的调用位置。显式限定符无匹配时不再退回 Primary。补充切面、类型处理器及拦截器等支撑规则。尚未证明每个 Supplier 参数在所有路径上的执行条件，不能将 lambda 标记解释为回调必然执行。

复现命令和目录职责见 [Engine 维护指南](../../../server/engine/README.md)。样本测试不读取历史裁决。未分类数是覆盖指标，不能代替准确率。
