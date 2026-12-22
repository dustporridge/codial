# 分类与静态分析

先查声明、调用和资源访问，再查角色、功能和业务归属。工作台关系缺失时，先判断两端有没有可匹配的契约。单元被标为核心层，或两个模块属于同一业务域，都不能证明服务之间存在调用。

## 按问题查阅

| 问题 | 入口 |
|---|---|
| L0 到 L5 分别负责什么 | [分层速览](#分层速览) · [分层归纳规范](分层归纳规范.md) |
| 类、方法、调用和辅助方法是否正确 | [源码事实与分析验收](源码事实与分析验收.md) |
| 怎么调试角色、复核冲突 | [静态分类与框架扩展](静态分类与框架扩展.md) · [Agent 分类复核](../agent/Agent分类修正.md) |
| 为什么工作台没有连线 | [功能链路、模块与跨工程关联](功能链路与业务模块.md) |
| 怎么加语言、框架或规则 | [引擎分层与扩展契约](引擎分层与扩展契约.md) |
| 修改后怎么确认没有退化 | [模块边界与四工程回归](模块边界与回归验收.md) |
| 如何评估自备的分类样本 | [专家模型离线评估](#离线评估) |

## 按技术栈查阅

- 后端见[通用规则](rules/backend/README.md)和[框架增强](rules/backend/框架增强规则.md)。专项验收覆盖 [Spring](acceptance/Spring静态分析验收规范.md) 和 [FastAPI](acceptance/FastAPI静态分析验收规范.md)。
- 前端见[通用规则](rules/frontend/README.md)、[Web 组件与请求](rules/frontend/Web.md)和[移动与桌面边界](rules/frontend/README.md#移动端与桌面工程的分析边界)。专项验收覆盖 [Vue 3](acceptance/Vue3静态分析验收规范.md)。

支持范围以[注册表](../../server/modules/classifier/engine/src/core/registry.rs)为准。探测到依赖只会选择增强插件。单条关系仍需由声明、调用点和绑定证据支持。

## 分层速览

以“从页面取消一次物化任务”为例，先看代码事实，再逐层看功能与业务范围。L0～L5 是分析职责的划分，不要求每层各建一份存储或依次完成全部规划。

| 层级 | 回答的问题 | 示例与负责模块 |
|---|---|---|
| L0 源码事实 | 有哪些声明、引用、调用和注册 | Vue 事件、Spring 控制器、FastAPI 路由和 HTTP 请求，见[引擎](../../server/modules/classifier/engine/src/pipeline) |
| L1 基础分类 | 单元和方法承担什么职责 | 页面驱动业务、客户端发出请求。见[静态仲裁](../../server/modules/classifier/engine/src/classify)和[复核](../../server/modules/classifier/src/review) |
| L2 功能链路 | 一个功能能追到哪些方法与资源 | 单个工程内的取消入口、协调方法和资源操作。见[入口链](../../server/modules/classifier/engine/src/graph/chains.rs) |
| L3 业务模块 | 本工程的功能如何归组 | 将取消、查询等功能放入任务管理模块。见[规划服务](../../server/modules/classifier/src/workbench/planning.rs) |
| L4 跨工程契约 | 哪个出口能对应另一个工程的入口 | 前端调用中台，中台调用量化服务。见[边界匹配](../../server/modules/classifier/src/workbench/boundaries.rs) |
| L5 业务域 | 哪些模块或功能共同支撑一个业务过程 | 在当前工作台选取多个工程的成员。见[工作台投影](../../server/modules/classifier/src/workbench/projection.rs) |

## 维护时先定位问题层

- 方法漏掉、同名误连、路由消失，先用[源码事实验收](源码事实与分析验收.md)复现。即使单元未分类，声明与已解析调用也应保留。
- 角色错误，先查命中规则与相反证据，再决定调整规则或按对象复核。方法职责会影响功能投影，不能凭角色改写源码。
- 业务归属错误，检查模块或业务域的版本与人工保护。修改分组不会产生新的服务调用。
- 新语言与框架接入见[扩展契约](引擎分层与扩展契约.md)。专家模型可做[离线评估](#离线评估)，扫描和业务规划均不依赖它。

[完整分层约束](分层归纳规范.md) · [工作台诊断](功能链路与业务模块.md) · [回归基线](模块边界与回归验收.md)

## 离线评估

[评估脚本](../../tooling/eval_pplx_decider.py)独立于服务端。当前 CLI 和 HTTP 不提供分类数据集导出或模型分流预览。运行前自行准备含 `input` 和 `label` 的 JSONL 文件，并确认样本可以发送到指定的模型服务。以下命令在 `server` 目录执行。

```powershell
python ../tooling/eval_pplx_decider.py --dataset target/classify.jsonl --base-url http://127.0.0.1:11434/v1 --model "本地模型名" --limit 20 --out-report target/classify-report.json
```

小样本只验证连通性。正式评估应按工程隔离训练和测试数据，核对[页面与路由的分类口径](rules/frontend/Web.md)，分别统计各角色误判和证据不足时的拒判。评估不写回工作区，修改分类仍需经过[复核](../agent/Agent分类修正.md)。
