# Web 组件、路由与请求

[Web 通用能力](../../../../server/modules/classifier/engine/src/frameworks/web/common.rs)与 [Vue](../../../../server/modules/classifier/engine/src/frameworks/web/vue)、[React](../../../../server/modules/classifier/engine/src/frameworks/web/react)、[Vite](../../../../server/modules/classifier/engine/src/frameworks/web/vite.rs) 分别注册。Angular、Next.js 的源文件可命中语言或 JSX 解析，但尚无独立的路由和依赖注入增强。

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

扫描结果的 `signals.frontend` 保存本地事实，`signals.component` 保存分类证据、最近核心归属 `ownerUnitIds`、去重页面 `pageUnitIds` 和复核标记 `review`。分类解释接口和开放该工具的 MCP Profile 中的 `codial_classify_explain` 可读取这些证据。支撑组件保留在页面链路的 `supportUnitIds`，独立业务组件进入核心层。

## 从页面核对接口

1. 用 [Vue SFC 拆分](../../../../server/modules/classifier/engine/src/frameworks/web/vue/sfc.rs)或 JSX 语法核对源位置。关闭框架增强时，Vue 仍需拆分脚本。
2. 用[导入解析](../../../../server/modules/classifier/engine/src/languages/typescript/resolution.rs)核对别名和重导出，确认事件处理函数与请求所在方法。仅有路径字符串无法确定 HTTP 调用。
3. 用[工程绑定](../../../../server/modules/classifier/engine/src/frameworks/web/bindings.rs)核对组件归属和请求来源。URL 的动态片段、接收者失效和多目标情况单独检查。
4. 用[工作台诊断](../../功能链路与业务模块.md)核对方法、路径、代理与目标服务，分别统计已匹配请求和可从入口追溯的功能。

组件种类由绑定事实推导，主职责还要经过[组件规则](../../../../server/modules/classifier/engine/src/frameworks/web/rules.rs)和统一仲裁。调试时同时看 `kind`、`signals.component` 和 `signals.classification`。
