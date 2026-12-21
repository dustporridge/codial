# Vue 3 静态分析验收规范

参考工程为 `D:/codes/version2/Attribution_Analysis/frontend`。目标是在关闭 Agent、模型及历史裁决后，从页面定位可触发的行为、依赖的组件和状态、真正触达的请求，以及响应如何影响 UI。以下为验收要求。配套阅读 [Spring](Spring静态分析验收规范.md) 和 [FastAPI](FastAPI静态分析验收规范.md)。

## 1. 从页面追到一次点击

以物化参照系管理页面为样本。下列文件相对于 `frontend/src/`。

| 源码位置 | 应提取的事实 |
| --- | --- |
| `app/router/routes.ts:62,216–218` | 父路由 /home 和相对子路由 quant/materialization 合成为 /home/quant/materialization，懒加载目标为 QuantMaterializationView.vue |
| `features/quant/materialization/QuantMaterializationView.vue:406` | 点击处理器为 doCancel，实参来自当前行 row.task_id |
| 同文件 595–605、1056–1069 | doCancel(taskId) 设置 cancellingId，等待 cancelMaterializeTask，成功后提示并调用 loadTasks，异常时提示错误，finally 清除状态 |
| `features/quant/materialization/api.ts:22` | 从 @/shared/api/endpoints/quant 重导出 cancelMaterializeTask。此处是符号转发 |
| `shared/api/endpoints/quant.ts:319–324` | 箭头函数调用 http.post，模板字符串含 encodeURIComponent(taskId) |
| `shared/api/client.ts` | 该 http 实例的 baseURL 是 /api，最终请求为 POST /api/quant/refs/tasks/{taskId}/cancel |
| 页面 908–911、1148 | loadTasks 调用 getMaterializeTasks(50)，onMounted 注册的是 reloadAll |

预期页面有多个独立触发路径。以下按触发点查看，路径上的分支不能被误读为所有步骤必然执行。

```text
/home/quant/materialization
  └─ QuantMaterializationView
      ├─ mounted → reloadAll → 初始化请求
      └─ click(row.task_id) → doCancel
          ├─ 写入 cancellingId
          ├─ await cancelMaterializeTask → POST 中断请求
          ├─ 成功 → loadTasks → getMaterializeTasks(50) → 更新 taskRows
          ├─ 异常 → 错误提示
          └─ finally → 清除 cancellingId
```

**关键反例**　页面加载不会自动发起中断请求。页面依赖这个 API 文件，也不能据此得到所有导出函数的执行边。点击事件、生命周期注册、符号重导出、实际调用、状态读写和 HTTP 请求需要分别记录。无法解析条件时标记可能触达。

## 2. 全工程期望的分析深度

| 对象 | 静态分析最低要求 |
| --- | --- |
| Vue SFC | 对齐原文件行号。分别提取 template、script、script setup 与类型声明，忽略注释示例。跟踪局部函数、箭头函数、回调、同名变量遮蔽 |
| 路由和布局 | 解析嵌套相对路径、绝对子路径、动态段、默认子路由、重定向、懒加载、RouterView。保留父子关系，不把布局公共功能复制给每个页面 |
| 组件 | 区分 import 与实际渲染。识别 props、emits、v-model、插槽及事件参数。组件抛事件和父组件响应分别建边 |
| 组合逻辑 | 从 composable 返回值、解构别名、ref、computed、watch、生命周期追到实际使用处。区分依赖读取与副作用 |
| Pinia | 从 defineStore 绑定实例，区分 state、getter、action 和 storeToRefs。两个 store 同名 action 不能串联 |
| 模块绑定 | 解析 tsconfig 和 Vite 别名、相对路径、默认与命名导入、多跳重导出、循环引用。显式导出优先，类型导入不产生运行时调用 |
| 请求 | 区分 Axios 实例、裸 Axios、fetch、请求封装与拦截器。解析 method、baseURL、模板参数、代理与重写，保留配置来源和动态段 |
| 数据 | 提取 interface、type、泛型响应、请求参数和表单数据。将类型依赖与实际值流分开 |

特别检查 `shared/api/client.ts` 中的裸 Axios 调用。仅给使用相应实例的请求拼接 /api，避免出现 /api/api 或跨实例污染。代理配置不足时保留 URL 模板，不强选后端。

## 3. 五类角色与展示

| 角色 | 样例或证据 |
| --- | --- |
| 入口 | 路由记录、应用挂载点、可验证的外部触发。页面中的点击是功能触发点，不需要把整页重复列为入口 |
| 核心 | QuantMaterializationView 编排任务状态、请求和列表刷新。具有独立业务状态流的子组件、store action、composable 也可作为核心 |
| 出口 | cancelMaterializeTask 等直接请求方法。API 转发文件只保留依赖关系 |
| 数据体 | 请求、响应、表单类型的真实定义。仅转发类型的文件不重复生成实体 |
| 支撑 | 纯 props/emit 展示组件、无业务副作用的格式化和通用 UI。展示组件挂到实际渲染它的父组件 |

不要按 shared、api、View、use 前缀或引用次数定层。局部 ref 控制展开收起不足以证明业务编排。一个 SFC 可以有主角色和多个方法职责。应用壳组合多个区域时，应保留各区域所属功能。

## 4. 验收矩阵

1. 两个页面从同一模块分别调用 A 和 B。入口级查询只出现对应请求，共享函数的反向查询准确列出调用者。
2. 只删除模板上的点击绑定。doCancel 声明和函数内部调用仍在，页面不再具有这条点击路径。若还有其他触发点，单独列出。
3. 将直连导入换为多跳重导出并重命名。目标不变。两个星号导出冲突时标为歧义，显式导出解除歧义。
4. 将静态路径换成运行时注入的 URL。未知部分保留为动态，禁止猜测目标服务。
5. 在冷扫、复扫及只修改一个被导入文件后，对比路由、渲染、调用点、出口和反向索引。每个确定边都应可跳回源码。

## 5. 如何解读当前数据

v18 本地样本有 187 个单元，未分类为零。只读契约分析得到 152 个 HTTP 出口，其中 150 个匹配服务，匹配项有 29 个尚未挂到功能。26 个未发现已解析调用者，3 个有调用者但未追到入口。另有 2 个动态请求未匹配。

优先复核这 29 个出口是否为未使用导出、框架注册、回调遗漏或跨文件绑定缺口。对确实没有使用的导出，保留“未发现调用者”就是正确结果。验收应逐条核对页面触发到请求的准确性，不能用零未分类证明完成。

## v19 交叉验证记录

原始扫描 187 个单元，未分类 0 个，语法诊断 2 条。已验证页面的 triggerPaths 中 @click → doCancel 能到达中断请求，onMounted → reloadAll 不包含该请求。exitPointIds 仍是整页汇总，不能用来判断某一次点击。未解析的动态处理器、跨组件 emit 转发和状态读写的完整追踪仍需补齐。

复现命令和目录职责见 [Engine 维护指南](../../../server/engine/README.md)。样本测试不读取历史裁决。未分类数是覆盖指标，不能代替准确率。
