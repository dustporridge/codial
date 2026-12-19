# 画布性能优化

> 本文保留分类设计和历史样例。涉及 TypeScript 服务端的代码与测试以 Git 基线 `c6d2c3e` 为准。当前实现见 [Rust 服务端](../server/Rust服务端.md) 和[源码事实与分析验收](../analysis/源码事实与分析验收.md)。

## 新模型的性能验收目标

- 以工程出口为中心查询时，先按工程和功能返回上游计数，展开时再读取调用点。高频鉴权、字典和公共 SDK 方法不得一次性拉取所有调用者。
- 跨工程默认展开一跳。后续展开按入口、出口和来源链路去重。服务调用环显示回边，资源共享不向其他使用者递归。
- 分别记录首次加载、继续展开和回到原视口的耗时、节点数、边数、响应大小。截断时展示剩余数量。参见[工作台方案](../analysis/功能链路与业务模块.md)。

以下章节保留旧版性能分析与当时的保护措施。Rust 版的覆盖范围需要单独验收。

---

## 一、问题现象与瓶颈定位

点击被大量上游业务链路共用的出口层方法或类（例如 `PermissionMapper.delete()`）时，前端画布出现明显卡顿甚至主线程假死，主要由以下三层原因叠加造成：

1. **后端图扩散缺少规模上限（扇入爆炸）**
   - 在 `relations.ts` 的类级 BFS 与「入口层 → 核心层 → 出口层」三段链路补全中，此前未限制节点与链路总数。
   - 对高扇入出口层节点，系统会把所有引用它的 `Service`、`Controller` 入口、同链路上的其他 `Mapper` 以及关联的 `VO`/`DTO`/`Support` 节点全部拉入同一次 `RelationView` 响应，导致单次视图膨胀到数十上百个节点与数百条挂载/连线。
2. **前端 `libavoid` 正交避障在主线程执行（卡死主因）**
   - [RelationCanvas.tsx](../../clients/web/src/features/canvas/RelationCanvas.tsx) 会将所有可见节点作为障碍物、所有连线提交给 [libavoidRouting.ts](../../clients/web/src/features/canvas/routing/libavoidRouting.ts) 在浏览器主线程跑正交避障与标签防碰撞松弛；当节点与连线数量超过数十条时，WASM 布线计算直接阻塞 UI 交互线程。
3. **大规模卡片渲染与同步回流测量**
   - 视图节点过多时，React 一次性渲染大量含方法/字段列表的节点卡片，并在 `useEffect` 中遍历所有 `.rc-method` 读取 `offsetTop`，触发浏览器同步重排（Layout Thrashing）。

---

## 二、已落地的优化措施

### 1. 后端高扇入图预算上限与截断标记
- **代码位置**：`relations.ts`、`contract.ts`
- **实现机制**：
  - 设置单次关联视图预算：`MAX_RELATION_NODES = 40`、`MAX_RELATION_CHAINS = 8`。
  - 在 BFS 邻域扩散与三段链路补全阶段达到预算上限即停止继续拉入新节点/链路，并在 `RelationView` 中返回 `truncated?: { shownNodes: number; reason: string }`。
- **回归测试**：`relations-budget.test.ts` 验证 50 条上游链路调用 `PermissionMapper#delete` 时，节点数稳定受控且附带 `truncated` 标记。

### 2. 前端 `libavoid` 与 DOM 测量熔断降级
- **代码位置**：[RelationCanvas.tsx](../../clients/web/src/features/canvas/RelationCanvas.tsx)
- **实现机制**：
  - 设置前端大图熔断阈值：`LIBAVOID_MAX_NODES = 45`、`LIBAVOID_MAX_EDGES = 90`。
  - 当 `data.nodes.length > 45 || data.edges.length > 90` 时：
    - 跳过异步 `routeWithLibavoid` 计算，直接使用同步零延迟的 `fallbackRoutes` 正交折线；
    - 跳过 `.rc-method` 逐行 `offsetTop` DOM 测量，避免大图下的同步回流卡顿。

### 3. 关联范围分级与纯上游收敛（`scope: 'core' | 'impact'`）
- **代码位置**：`relations.ts`、[RelationPanel.tsx](../../clients/web/src/features/canvas/RelationPanel.tsx)
- **实现机制**：
  - **出口层纯上游 + 测试类过滤**：出口层中心回退类级 BFS 时仅沿 `direction === 'in'` 回溯，不在上游 Service 上向下/旁路扩散无关模块与全量 DTO，且默认跳过 `*Test`/`test_*.py` 测试单元。
  - **主链路聚焦（`scope = 'core'`，默认）vs 跨模块影响面（`scope = 'impact'`）**：自动依据模块归属（`moduleId`）、业务主词干（如 `PermissionMapper` ↔ `PermissionService`）与方法名命中对多条关联链路分级；默认只展示核心主链路并在 `relatedChains` 返回关联链路清单，画布顶部提供 **「核心主链 / 全部关联 (+N)」** 一键切换。

### 4. 配套画布交互稳定性优化
- **默认排版疏朗化**（[RelationCanvas.tsx](../../clients/web/src/features/canvas/RelationCanvas.tsx)）：放大 `BAND_GAP`（`220`）、`NODE_GAP`（`28`）、`MOUNT_ROW_OFFSET`（`84`）、`MOUNT_ROW_GAP`（`22`）、`MOUNT_GRID_GAP`（`48`），给正交走线留出充足通道。
- **主干坐标锚定**（[RelationCanvas.tsx](../../clients/web/src/features/canvas/RelationCanvas.tsx)）：解耦画布 `translate` 与动态 `bounds.minX / minY`，并锁定同中心同方向下的 `minTrunkSpan`，切换显示范围（如“只显示类结构”）时主干三层保持原地不动。

---

### 工程模块与高扇入表

模块连线按表建立倒排索引。单表关联超过 24 条功能时保留表信息，跳过该表的两两连线。直接调用仍然展示。回归样例用 2,000 条功能共享一张表，验证保留 1,999 条真实调用。

[模块画布](../../clients/web/src/features/explorer/ModuleOverviewPanel.tsx)每页最多绘制 80 条功能，定位功能时跳转到对应页。查询仍返回模块的完整链路摘要，分页仅限制图形渲染规模。

## 三、后续可选演进方向

**首扫工作台的加载顺序**。首屏读取工作区功能链路清单，在当前工程建立分组、主归属和反向定位索引。总览按页绘制卡片，展开后才渲染分组内的功能。进入功能关系图时读取该模块的关联，选中功能才展开方法图。工程内模块图按需加载 ELK，在没有可见连接时跳过布局。自动模块与已确认模块使用相同的查询和图规模限制。大工程验收时分别记录首屏、首次打开模块和首次展开链路的耗时，确认没有等待 Agent 或一次性渲染全部链路。

1. **按需展开截断链路**：前端识别 `view.truncated` 后，在画布顶部/侧边展示“已截断部分高扇入链路”提示，并支持按模块筛选或按需分页展开剩余上游调用方。
2. **请求体按显示开关裁剪**：当客户端传 `nodeKind: 'class'` 或关闭 `fields` 时，服务端直接省略未启用的 `fields` / `siblings` 载荷，仅保留计数，进一步压缩 `/api/relations` 传输体积。
3. **`libavoid` Web Worker 化**：将 `routeWithLibavoid` 迁入独立 Web Worker（带取消令牌），使中等规模图在复杂避障计算期间也完全不阻塞主线程点击、拖拽与缩放。
