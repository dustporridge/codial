# Web 框架增强规则

> 当前实现见 Rust 引擎的[前端语法分析](../../../../server/engine/src/syntax/frontend.rs)、[Vue 模板提取](../../../../server/engine/src/frameworks/vue/mod.rs)和[组件分类](../../../../server/engine/src/semantic/frontend.rs)。下半部分列出各框架的长期目标。

[五类职责与页面聚合](./README.md) · [移动与桌面增强规则](./移动与桌面.md)

## 已实现的 Vue 3 与 React 组件分类

路由定义归入口层。扫描器分别构建方法调用关系和组件渲染关系。前者回答谁驱动数据，后者回答谁渲染了谁。两者独立计算，避免一张表格因为所在页面发请求就被提升到核心层。

| 目录和画布标签 | 分类 | 识别条件 |
| --- | --- | --- |
| 页面 `route-view` | 核心层 | 可静态解析的路由记录指向该组件。页面内的请求保留为证据 |
| 业务组件 `business-component` | 核心层 | 直接请求、调用可追踪到请求的方法、执行 Store 动作或写入、执行导航等 |
| 编排组件 `coordinator` | 核心层 | 渲染至少两个不同的核心子组件，且存在路由占位或对子组件同时有数据绑定和事件监听 |
| 展示子组件 `presentation` | 支撑层 | 依附其他组件渲染或声明了展示契约，没有独立业务行为 |
| 公共组件 `shared-ui` | 支撑层 | 由至少两个不同的路由页面实际渲染，未发现自身业务行为或下属核心组件 |
| 布局 `layout`、组件 `component` | 支撑层 | 仅承载路由占位、被动装配核心组件或证据有限 |

公共组件是基于跨页复用的静态判断。多个 URL 指向同一页面只计一次。复用次数不会覆盖核心职责。静态分析无法单凭复用证明业务无关性，Agent 和人工可以继续复核。只读取 Store、读取路由参数、仅导入接口或只声明本地状态均不足以确认独立业务行为。

Vue 模板提取实际标签、属性和事件，指令表达式用 TypeScript 语法树解析。React 提取 JSX 渲染和回调，支持路由对象和显式绝对路径的 JSX Route。方法调用沿导入别名、再导出和可解析的解构关系传播。解析不到的动态组件不连到同名文件。每次扫描都会重算归属和复用范围，即使该组件本身命中缓存。

以 `transport.get('/items')` 为例，若 `transport` 从本地模块导入，扫描器会检查该模块是否通过已知 HTTP 客户端工厂创建了这个实例。换成普通 `Map` 后，即使调用处没有改动，重扫也会撤回相关请求证据。仅凭变量名 `transport` 或目录名 `api` 无法认定网络访问。

扫描结果的 `signals.frontend` 保存本地事实，`signals.component` 保存分类证据、最近核心归属 `ownerUnitIds`、去重页面 `pageUnitIds` 和复核标记 `review`。分类解释接口与 MCP 的 `codial_classify_explain` 可读取这些证据。支撑组件保留在页面链路的 `supportUnitIds`，独立业务组件进入核心层。公共组件在页面画布上默认只展开到组件本身。

## 请求出口的重构目标

| 代码行为 | 节点职责 | 需要保留的出口证据 |
| --- | --- | --- |
| 页面内直接调用 `fetch` | 页面保持核心层 | 对应交互方法或 setup 作用域、调用位置、HTTP 方法和原始 URL |
| 业务组件通过 Hook 调用 API 封装 | 业务组件归核心层，纯请求适配器归出口层 | 追踪到实际请求点，Hook 和上游组件只保留引用 |
| 同一 API 封装由两页使用 | 两个页面分别保留 | 同一出口关联两条来源路径，反查时两页都可达 |
| 只导入客户端、读取路由参数或本地状态 | 依实际职责分类 | 不生成外部调用 |
| 读写 IndexedDB、文件或设备 | 直接适配器归出口层 | 操作与资源目标，不参与 HTTP 匹配 |

现有 `signals.frontend.requests` 包含语法候选，尤其是尚待验证接收者的导入调用。只有核实访问行为后才可生成有效出口。解析目标服务、保留动态地址、生成统一 `ExitPoint` 和按交互精确反查是下一阶段任务。

## 各框架目标规则

以下是长期设计。框架依赖只触发检测，具体分类仍需源码证据。全局注册、运行时路由、跨组件回调的完整数据流分析仍需补充。

| 框架 | 入口层 | 核心层 | 出口层 | 支撑层 | 数据体 |
| --- | --- | --- | --- | --- | --- |
| Vue 3 | createApp 挂载、Vue Router | 路由目标 SFC、业务编排 | 请求封装、浏览器存储 | Layout、子组件、辅助 Composable | Props、ref、Pinia 状态 |
| React | 根挂载、React Router | 页面组件、业务流程 | HTTP、存储适配器 | 子组件、辅助 Hook | Props、useState、Store 切片 |
| Angular | bootstrap、Routes | 路由目标组件、业务服务 | HttpClient 适配器 | 指令、管道、布局 | Input、Signal、表单值 |
| Next.js | 文件路由 | 页面导出、业务动作 | 服务请求、存储访问 | layout、loading、共享组件 | 路由参数、返回模型、客户端状态 |

**三层共用证据**：L1 提取页面注册、模板和资源事实，L2 按控件与回调还原操作，L3 结合导航、菜单、业务模型和页面专属操作归纳。Vue 与 React 的父路由、Angular 的挂载路径、Next.js 的业务路径段可提供候选。共享 Layout、路径分组和服务端处理器不能单独决定模块。每层可以按需复核，首扫验收见 [前端总体设计](./README.md)。

## 1. Vue 3

在 Vue 适配器与前端公共解析基础上增强。依据 [Vue Router 嵌套路由](https://router.vuejs.org/guide/essentials/nested-routes.html) 处理父子路由的渲染位置。

1. 解析 SFC 的 script、script setup 和 template，保存块偏移，统一转换回原文件行列。关联 setup 暴露的名称、Options API 的 methods、components 及模板局部作用域。
2. 从 `app.use(router)` 追踪 `createRouter({ routes })`。展开可解析的常量、导入和 children。相对子路径与父路径合并，绝对子路径保留原值，空子路径保留默认子页。静态解析 `component`、命名视图 `components` 和懒加载 import。重定向记录目标，不生成新页面定义。
3. 将模板标签按局部注册、导入别名、全局注册解析到组件。识别短横线与 PascalCase 对应关系。结合 RouterView 区分布局与叶子页。动态 `component :is` 只连接能确定的目标。
4. 提取 `@click.stop`、`v-on`、`defineEmits`、`v-model` 以及生命周期。将子组件 emit 的事件名匹配到当前父组件实例的监听属性。区分内联表达式、方法引用和参数。
5. 追踪 `ref / reactive / computed`、`defineStore` 两种定义、`storeToRefs` 和动作。将状态与 action 分离，沿 Composable 返回对象追踪解构别名。把 watch 记作监听关系，避免每个监听都生成业务功能。

**验收样例**

```text
/orders → Layout → children: path="" → import("./List.vue")
List.vue → <OrderTable @cancel="onCancel" />
OrderTable → emit("cancel", id) → onCancel → store.cancel(id) → api.cancel(id)
```

应得到一个列表页、一个布局、一个取消触发点。仅导入未使用的 Detail 不应出现渲染边。路由表来自运行时接口时保留未解析注册点。

## 2. React

扩展 React 适配器。依据 [React Router 路由规则](https://reactrouter.com/start/declarative/routing) 将声明式与对象式写法归一。

1. 解析 `createRoot(...).render(...)`、`hydrateRoot` 和 RouterProvider。将 `<Routes>/<Route>` 与 `createBrowserRouter` 等路由对象转为父子记录，处理 index、无路径布局、Outlet、element、Component 和可解析的 lazy 导入。
2. 从路由目标解析函数、类、默认导出、memo 和 forwardRef 包装。仅对 JSX 中出现的组件或显式创建的元素生成渲染关系。保留条件分支和列表位置，避免按运行时列表长度复制组件。
3. 将原生 JSX 事件绑定到方法或内联函数。自定义组件的回调属性先记录传参，再查找子组件调用点。对 useCallback 追踪参数函数，useEffect 记录副作用与依赖，清理回调单独标注。
4. 关联 useState 的值与 setter、useReducer 的 dispatch 与 reducer、Context 与最近可确定的 Provider。对 Redux Toolkit 连接 slice、action、selector；对 Zustand 跟踪 create 返回的 Store、选择器和更新方法。未确定具体 action 时保留候选。

**验收样例**

```text
<Route path="orders" element={<Orders />} />
Orders → <Table onCancel={cancelOrder} />
Table → <button onClick={() => onCancel(row.id)} />
```

点击经回调参数到达 Orders.cancelOrder。相同 Table 被归档页复用时，不能连到另一个页面的回调。仅使用 useState 的普通组件不升级为页面。

## 3. Angular

新增 Angular 适配逻辑，复用 TS 符号表，使用与项目版本兼容的 Angular 模板解析器。参考 [Angular 路由定义](https://angular.dev/guide/routing/define-routes)。

1. 解析 `bootstrapApplication`、NgModule bootstrap、`provideRouter`、`RouterModule.forRoot/forChild`。展开 children、loadComponent、loadChildren 和可解析的模块导出。保留 redirectTo、守卫和 outlet。
2. 依据来自 Angular 的 Component 装饰器关联 class、selector、template、templateUrl。构建 standalone imports 和 NgModule 可见范围，在该范围内匹配元素和属性选择器。模板与 TS 文件保留各自定位。
3. 将 `(click)`、输出事件、`[input]`、`[(ngModel)]` 与对应成员关联，补充 signals、表单和异步管道的读写事实。关联 Output.emit 与父模板监听。
4. 解析构造器注入、`inject(Token)` 和局部 providers。优先使用最近的明确绑定，解析 useClass、useExisting。无法确定工厂返回值时保留 token。沿 Observable 订阅或模板消费找到 HttpClient 请求，区分请求构造与实际消费。

**验收样例**

```text
orders → loadComponent → OrdersComponent → orders.html
(click)="save()" → inject(OrderService).save → HttpClient.post
```

懒加载页面关联外部 HTML，保存操作能到达请求声明。两个模块定义同名 selector 时按可见范围绑定。只有 Injectable 装饰器的服务不自动归入出口层。

## 4. Next.js

复用 React 组件和方法分析。先按 [Next.js 项目结构](https://nextjs.org/docs/app/getting-started/project-structure) 识别文件职责，再合并 JSX 关系。以具体 Next 应用根为边界，避免普通 React 工程的同名目录被误判。

| 约定 | 处理 |
| --- | --- |
| app 或 src/app 下的 page | 合成导航记录，指向默认导出。路由组不进入 URL，动态段保留参数 |
| layout、template、loading、error | 记录适用子树与包装关系，不单独生成页面 |
| 平行插槽、拦截路由 | 保留插槽和上下文，不能确定最终路径时保留候选 |
| pages 或 src/pages | 解析 index、嵌套路径、动态参数及自定义页面扩展名，排除特殊文件 |
| app 下的 route、pages/api | 生成服务端接口事实，排除页面列表。不能仅因导出 GET 就判定为路由 |

1. 分开记录页面身份与执行环境。App Router 追踪 `'use client'` 边界及其导入依赖，保留服务端渲染组件。Pages Router 区分页面渲染与服务端数据加载。
2. 从 Link、router.push 等提取跳转目标。通过表单 action 或可追踪的调用连接 Server Action，记录客户端到服务端的边界，不能猜测不存在的 HTTP 地址。
3. 合并 React 和文件路由结果。同一页面有多条渲染路径时共享声明，保留各自的导航上下文。服务端读取资源与浏览器发起请求分别标注。

**验收样例**

```text
app/(shop)/orders/[id]/page.tsx     → /orders/[id]
app/(shop)/orders/layout.tsx        → 共享布局
app/api/orders/[id]/route.ts        → 服务端接口
pages/help/index.tsx                → /help
```

预期两个页面、一个布局、一组接口。页面中的客户端按钮调用服务端动作时可跨环境追踪，接口处理器不计入页面数。
