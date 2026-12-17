import {
  classifyMountSlots,
  groupCorridorColumns,
  MOUNT_LAYER_ORDER,
  VIRTUAL_TRUNK_LAYERS,
  type CanvasDirection,
  type MountSlotKey,
} from './swimlaneWindow';
import {
  FIELD_CONTAINER_MAX_H,
  FIELD_ROW_H,
  HELPER_CONTAINER_MAX_H,
  HELPER_SECTION_HEAD_H,
  METHOD_CONTAINER_MAX_H,
  METHOD_ROW_H,
  MOUNT_UNIT_KIND_ORDER,
  NODE_H,
  NODE_W,
  partitionNodeMethods,
  resolveEffectiveNodeMode,
  type CanvasData,
  type CanvasEdge,
  type CanvasField,
  type CanvasLaneSlot,
  type CanvasMethod,
  type CanvasMount,
  type CanvasNode,
  type CanvasNodeMode,
  type CanvasSelfRef,
} from './canvasMeta';

/**
 * ★ 主干（trunk）的推进顺序 —— 入口层 → 功能层 → 基础层 → 表。
 *
 * ★★★ v10：主干和挂载**彻底分开** ★★★
 *
 *   主干 = 「脊柱」—— 入口 → 功能 → 基础，一路向下。
 *   挂载 = 数据体（在主干两段之间流动）/ 支撑层（挂在主干节点旁边）。
 *
 *   旧的 LAYER_ORDER 把 data / support 也当成一层排在最后，
 *   视觉上就成了「第五层」，读不出「它们是横切的」这层意思。
 */
const TRUNK_ORDER = ['entry', 'function', 'foundation', 'table'];

/** 挂载节点（数据体 / 支撑层）的尺寸 —— 比主干节点小。 */
const MOUNT_W = 236;
const MOUNT_H = 40;

/**
 * ★★★★ v35：主干带之间的间距 —— **三层统一**。
 *
 * ★ 用户原话：
 *   「入口层、功能层、基础层要有相同间距，且间距大小要合适」
 *
 * ★ v27 及之前的实现：
 *   `offset += NODE_W + laneWidth + BAND_GAP`
 *   —— `laneWidth` 是「这条带有几个支撑挂载」的宽度。
 *   于是**有支撑挂载的带**和**没有的带**间距不同 ——
 *   画布上就变成「有的层挨得近、有的层离得远」，读不出层级的平行关系。
 *
 * ★ v28 的做法：
 *   支撑挂载**不再占用主干推进方向的宽度** ——
 *   它们改成**横切**（上下摆开），所以主干带可以等距排布。
 *
 * ★★★★ v35：**带宽到 180px** —— 为了让带间空隙**装得下一列挂载框** ✅
 *
 *   ★ 为什么：
 *     v35 用「跨带网格」把数据体**横向铺开**，
 *     而横向铺开需要**足够的列**。
 *     带间空隙 = `BAND_GAP`（96px），
 *     而挂载框 `MOUNT_W`（156px）+ 列间距（28px）= 184px
 *     → 96px 的空隙**装不下**一列 → 每条带只有 1 列
 *     → 数量多时还是竖着叠 ❌
 *
 *   ★ 180px ≥ 184 - 28 = 156 → 刚好装得下一列 ✅
 *     ⇒ 三条带 × 2 列 = **6 列** → 数据体/支撑层能铺成好几排 ✅
 *
 *   ★ 代价：画布变宽（要横向滚动）——
 *     但换来了「数量多时不再是一根柱」，
 *     这是用户明确要的 ✅
 */
const BAND_GAP = 220;

/**
 * ★★★ v28：主干节点之间的间距（带内节点竖排 / 横排的间隔）。
 */
const NODE_GAP = 28;

/**
 * ★★★ v28：**挂载行**的偏移 —— 主干带上方 / 下方留出的空间。
 *
 * ★ 横向模式：
 *   · 数据体 → 落在主干**上方**（横切摆开）
 *   · 支撑层 → 落在主干**下方**（横切摆开）
 *
 * ★ 纵向模式：
 *   · 数据体 → 落在主干**左侧**
 *   · 支撑层 → 落在主干**右侧**
 *
 * ★ 为什么是「上方 / 下方」而不是「后面」：
 *   用户原话「支撑层、数据体在画布中显示是在对应链路位置横切摆开，
 *   不是在基础层后面，而是在链路的两边，比如数据体在上边，支撑层在下方」。
 *
 * ★ 这也符合语义：
 *   数据体是**层间流动的载体**（横切在链路中间），
 *   支撑层是**挂在这段上的工具**（横切在这段旁边）——
 *   它们本来就不该占一条「主干带」。
 */
const MOUNT_ROW_OFFSET = 84;

/** 挂载行内部的行距（同一条挂载行上多个框的间隔）。 */
const MOUNT_ROW_GAP = 22;

/**
 * ★★★★ v35：**挂载网格的列间距** —— 横向排开的相邻挂载框之间的间隔。
 *
 * ★ 为什么需要独立于 `MOUNT_ROW_GAP`：
 *   · `MOUNT_ROW_GAP`（8px）= **同列内**上下两框的间距（很紧）
 *   · `MOUNT_GRID_GAP`（28px）= **相邻列**之间的间距（要能看清归属）
 *
 * ★ v35 用「跨带网格」把数据体**横向铺开**，
 *   列间距太紧会让人分不清哪个框属于哪一段 → 给足留白 ✅
 */
const MOUNT_GRID_GAP = 48;

/**
 * ★★★ v29：**六区分段** —— 「左上/左下、中上/中下、右上/右下」。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 用户原话
 * ══════════════════════════════════════════════════════════════
 *
 *   「围绕链条，有左上/下，中上/下，右上/下，
 *     尽量将数据体和支撑层靠近对应的入口、功能、基础层，
 *     不要串在一起」
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 怎么落地
 * ══════════════════════════════════════════════════════════════
 *
 *   主干带本身已经分成了 **entry / function / foundation** 三段。
 *   我们把主干带在**推进方向**上的 x 区间切成三段：
 *
 *     ┌──────────┬──────────┬──────────┐
 *     │  入口段   │  功能段   │  基础段   │  ← 主干带
 *     ├──────────┼──────────┼──────────┤
 *     │ 左上     │  中上     │  右上     │  ← 数据体行
 *     │ 左下     │  中下     │  右下     │  ← 支撑层行
 *     └──────────┴──────────┴──────────┘
 *
 *   每个挂载框**优先落在它自己那一段**里，
 *   段里塞不下才往**相邻段**借位。
 *
 * ★ 关键取舍：
 *   段的边界**跟着主干带走**（不是平均三等分）——
 *   入口段通常只有 1 个节点、基础段可能有 3 个，
 *   平均三等分会算出一堆「空段」。
 *
 * ★ `SEGMENT_GAP` 是段与段之间的**最小留白** ——
 *   避免「入口段的数据体」和「功能段的支撑层」贴在一起糊成一团。
 */
const SEGMENT_GAP = 64;

/**
 * ★★★ v29：**节点防重叠的最小间隙**。
 *
 * ★ 任何两个节点在**同一行**（横向模式：同一 y 带）上的最小间距。
 * ★ 保证「任何情况下都不会互相遮挡」。
 */
const MIN_NODE_GAP = 24;

/** 横截面（垂直于主干方向）的起点。 */
const CROSS_START = 40;

/**
 * ★★★ v10：布局算法 —— 「主干 + 挂载」。
 *
 * ══════════════════════════════════════════════════════════════
 * 布局分成两件事
 * ══════════════════════════════════════════════════════════════
 *
 *   ① **主干** —— 三个链路层各占一条「带」（band），
 *     带内节点竖排（横向模式）/ 横排（纵向模式），
 *     各带的横截面**居中对齐**。
 *
 *   ② **挂载** —— 数据体和支撑层**不占带**：
 *     · 数据体 → 落在「上游 → 下游」的**中点**，往外侧偏开
 *       （视觉：数据在这两段之间流动）
 *     · 支撑层 → 落在**宿主节点的旁边**
 *       （视觉：它是挂在这一段上的工具 / 配置）
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 为什么支撑层要「加宽带」
 * ══════════════════════════════════════════════════════════════
 *
 *   支撑节点要放在宿主旁边，就得有地方放。
 *   带内节点是紧凑竖排的（间隔只有 12px），塞不进去 ——
 *   所以**有支撑挂载的带要加宽**，给它留出旁边那一列。
 */
export function layoutCanvas(
  nodes: {
    id: string;
    label: string;
    layer: string;
    kind: 'entry' | 'unit' | 'table' | 'method';
    unitKind?: string;
    sub?: string;
    focus?: boolean;
    methods?: CanvasMethod[];
  /** 折叠待按需展开的辅助方法（点击右上角展开后在独立辅助容器内展示） */
  helperMethods?: CanvasMethod[];
    /** ★★★ v21：字段 —— 数据体框里的字段（占高度） */
    fields?: CanvasField[];
    /** ★★★ v31：类内关联 —— 结构化，前端画框内箭头 */
    selfRefs?: CanvasSelfRef[];
  }[],
  edges: CanvasEdge[],
  direction: CanvasDirection,
  mounts: CanvasMount[] = [],
  options?: {
    minTrunkSpan?: number;
    contractLayers?: ReadonlySet<string>;
    nodeMode?: CanvasNodeMode;
    expandedNodeIds?: ReadonlySet<string>;
    virtualizedLayers?: ReadonlySet<string>;
    /** 用户拖拽移动主干泳道（entry / function / foundation）后的相对偏移 */
    laneDrags?: Readonly<Record<string, { dx: number; dy: number }>>;
    /** 当前正在拖拽的泳道层，用于在到达最小间距时只夹紧当前拖动泳道 */
    activeDragLayer?: string | null;
  },
): CanvasData {
  const metaById = new Map(nodes.map((n) => [n.id, n]));

  // ── 主干 vs 挂载 ──
  //
  // ★★★ v28：**未分类**也算挂载域 ★★★
  //
  //   未分类的单元**不属于链路上的任何一段** ——
  //   它既不是「层间流动的载体」，也不是「挂在某段上的工具」，
  //   而是「我们还不知道它在哪一层」。
  //
  //   ★ 如果把它当主干带，它会独占一条带（排到最后），
  //     看起来就像「第四个层」—— 那是在撒谎。
  //   ★ 所以它归到挂载域，横切排在支撑层下方，
  //     视觉上就传达「这些是待定的，不在主链路上」。
  const isMountLayer = (layer: string): boolean =>
    layer === 'data' || layer === 'support' || layer === 'unclassified';
  const trunkNodes = nodes.filter((n) => !isMountLayer(n.layer));
  const mountNodes = nodes.filter((n) => isMountLayer(n.layer));

  // ── 按层分桶（只分主干）──
  const buckets = new Map<string, string[]>();
  for (const n of trunkNodes) {
    const arr = buckets.get(n.layer) ?? [];
    arr.push(n.id);
    buckets.set(n.layer, arr);
  }

  // A local implementation introduces a UML node outside its lane. Proxy
  // interfaces without implementations (e.g. MyBatis) stay inside their lane.
  const owners = new Map<string, string[]>();
  for (const edge of edges) {
    if (edge.kind !== 'implements' || !metaById.has(edge.from) ||
        metaById.get(edge.to)?.unitKind !== 'contract') continue;
    const refs = owners.get(edge.to) ?? [];
    refs.push(edge.from);
    owners.set(edge.to, refs);
  }
  const before = new Map<string, string[]>();
  for (const [layer, ids] of buckets) {
    const attached = ids.filter(id => owners.has(id));
    if (!attached.length) continue;
    before.set(layer, attached);
    buckets.set(layer, ids.filter(id => !owners.has(id)));
  }
  const reserve = (layer: string) => before.has(layer) || options?.contractLayers?.has(layer)
    ? NODE_W + 64 : 0;

  // ── 主干层序 ──
  const layers = [...buckets.keys()].sort((a, b) => {
    const ia = TRUNK_ORDER.indexOf(a);
    const ib = TRUNK_ORDER.indexOf(b);
    return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
  });

  const positions = new Map<string, { x: number; y: number }>();

  // ★★★ v8：方法列表的**可见行数** —— 布局和渲染必须用同一个口径，
  //   否则框的高度和实际内容对不上（会溢出或留白）。
  //
  //   ★ 规则：最多 MAX_ROWS 行（高亮方法 + 最多 MAX_SIBLING_METHODS 个邻居）；
  //     高亮方法**永远占一行**。
  const effectiveModeOf = (id: string): 'minimal' | 'standard' | 'full' =>
    resolveEffectiveNodeMode(options?.nodeMode, id, options?.expandedNodeIds);

  const methodsContainerHeightOf = (n: (typeof nodes)[number]): number => {
    const mode = effectiveModeOf(n.id);
    if (mode === 'minimal' || n.layer === 'data') return 0;
    const part = partitionNodeMethods(n, mode === 'full');
    const functionalH =
      part.shownFunctional.length > 0
        ? Math.min(part.shownFunctional.length * METHOD_ROW_H, METHOD_CONTAINER_MAX_H) + 10
        : 0;
    const helperH =
      part.shownHelpers.length > 0
        ? HELPER_SECTION_HEAD_H +
          Math.min(part.shownHelpers.length * METHOD_ROW_H, HELPER_CONTAINER_MAX_H) +
          12
        : 0;
    return functionalH + helperH;
  };

  /** 五类节点中仅数据体（data）展示类内字段，其余四类（入口/功能/基础/支撑）统一只展示方法。 */
  const allowsNodeFields = (layer: string): boolean => layer === 'data';

  /** 字段滚动容器高度 —— 未达上限按实际条数自适应，超出 FIELD_CONTAINER_MAX_H 内部滚轮滚动。 */
  const fieldsContainerHeightOf = (n: (typeof nodes)[number]): number => {
    if (!allowsNodeFields(n.layer)) return 0;
    if (effectiveModeOf(n.id) === 'minimal') return 0;
    const all = n.fields ?? [];
    if (!all.length) return 0;
    return Math.min(all.length * FIELD_ROW_H, FIELD_CONTAINER_MAX_H) + 10;
  };

  const heightOf = (n: (typeof nodes)[number]): number => {
    const methodsH = methodsContainerHeightOf(n);
    const fieldsH = fieldsContainerHeightOf(n);
    const head = NODE_H + (n.unitKind === 'contract' ? 18 : 0);
    if (!methodsH && !fieldsH) return head;
    const bothGap = methodsH > 0 && fieldsH > 0 ? 6 : 0;
    return head + methodsH + fieldsH + bothGap;
  };

  /**
   * ★★★ v12：挂载节点（数据体 / 支撑层）的高度。
   *
   *   ★ 为什么单独一个函数：
   *     挂载节点默认只有一行（MOUNT_H = 34px）——
   *     它们是「流动的载体」，不是「类框」，不该占大空间。
   *
   *   ★ 但**有方法时必须撑开**（用户反馈）：
   *     `AgentModelRuntime`（Lombok @Data 的 POJO）有 18 个 getter/setter，
   *     它挂在链路中间 —— 如果还按 34px 画，
   *     方法行要么被裁掉、要么糊成一团。
   *
   *   ★ 代价：数据体一多，画布会变高 ——
   *     但这正是「我要看到方法」的代价，值得。
   */
  const mountHeightOf = (n: (typeof nodes)[number]): number => {
    // ★★★ v29：**纵向模式用紧凑高度** ★★★
    //
    //   ★ 为什么：
    //     纵向模式下推进方向是 **y**，
    //     三层主干带的间距只有 `BAND_GAP`（96px）——
    //     一个带方法/字段的数据体框（可达 154px）**塞不进**，
    //     硬塞就会**压住相邻的带** ❌
    //
    //   ★ 纵向模式是「密集视图」——
    //     框是细长条，方法/字段不展开；
    //     想看方法/字段切回横向模式。
    const head = MOUNT_H + (n.unitKind === 'contract' ? 22 : 0);
    if (direction === 'vertical') return head;

    const methodsH = methodsContainerHeightOf(n);
    const fieldsH = fieldsContainerHeightOf(n);
    if (!methodsH && !fieldsH) return head;
    const bothGap = methodsH > 0 && fieldsH > 0 ? 6 : 0;
    return head + methodsH + fieldsH + bothGap;
  };

  // ══════════════════════════════════════════════════════════
  // ★★★ v10：挂载点索引
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 支撑挂载按**宿主**分组 —— 同宿主的多个支撑要占**不同的车道**，
  //     否则它们会叠在一起。
  //
  //   ★ 车道数 = 某条带里「单个宿主的最大支撑数」——
  //     带内节点在横截面上是错开的（竖排 / 横排），
  //     所以每个宿主可以各占一条车道。
  const supportByHost = new Map<string, CanvasMount[]>();
  for (const m of mounts) {
    if (m.domain !== 'support' || !m.host) continue;
    const arr = supportByHost.get(m.host) ?? [];
    arr.push(m);
    supportByHost.set(m.host, arr);
  }

  // ── 数据体挂载 —— 挂在两节点之间 ──
  // ★★★ v28：数据体挂载 —— **单边也要算** ★★★
  //
  //   ★ 旧实现要求 `m.from && m.to` 同时存在 ——
  //     但真实数据里**大量**数据体只有一边：
  //     `ApiResponse` 只挂在入口的返回值上（`to` 有、`from` 空），
  //     `PoolCreateRequest` 只挂在入参上（`from` 有、`to` 空）。
  //
  //   ★ 少了一边就整条挂载被丢掉 ——
  //     数据体既没有框、也没有连线 ❌
  //
  //   ★★★★ v28：**只有 host 的也要算** ★★★★
  //
  //   ★ 真实场景（方法级视图）：
  //     `AgentModelRuntime` 的挂载是
  //     `{ domain: 'data', host: 'X#method', from: '', to: '' }`
  //     —— 它是「这个方法体里用到的数据体」，
  //     没有明确的上下游，但**有宿主**。
  //
  //   ★ 旧实现 `m.from || m.to` 把它漏掉了 ——
  //     结果它成了孤儿，被甩到画布最尾巴 ❌
  const dataMounts = mounts.filter(
    (m) => m.domain === 'data' && (m.from || m.to || m.host),
  );

  // ── 每条带的「支撑车道数」──
  const lanesOf = new Map<string, number>();
  for (const layer of layers) {
    let maxLanes = 0;
    for (const id of buckets.get(layer) ?? []) {
      const n = supportByHost.get(id)?.length ?? 0;
      if (n > maxLanes) maxLanes = n;
    }
    lanesOf.set(layer, maxLanes);
  }

  // ══════════════════════════════════════════════════════════
  // ★★★ v10：主干带的位置
  // ══════════════════════════════════════════════════════════
  //
  //   横向：带从左到右排；纵向：从上到下排。
  //
  //   ★ 每条带的推进步长 = 本带宽度 + **支撑车道宽度** + 带间距。
  //     支撑车道必须**预留出来** ——
  //     否则支撑节点会压到下一条带的节点上。
  const methodNodeOf = (classId: string): string | undefined => {
    if (classId.includes('#')) return undefined;
    const prefix = `${classId}#`;
    const hits = nodes.filter((n) => n.id.startsWith(prefix));
    return hits.length === 1 ? hits[0]!.id : undefined;
  };

  const mountNodeIdOf = (unitId: string): string =>
    metaById.get(unitId) ? unitId : (methodNodeOf(unitId) ?? unitId);

  const lanes: CanvasLaneSlot[] = [];
  const CORE_TRUNK_SLOTS = ['entry', 'function', 'foundation'] as const;
  const LANE_LABELS: Record<string, string> = {
    entry: '入口层',
    function: '核心层',
    foundation: '出口层',
    table: '数据表',
  };

  if ((direction as CanvasDirection) === 'horizontal') {
    // ══════════════════════════════════════════════════════════
    // ★★★ 横向布局：
    //   - 仅保留入口 / 功能 / 基础三条核心主干泳道（支持用户拖拽移动位置）
    //   - 数据体 / 支撑层 / 未分类不套额外泳道框，按关联范围自由落位并随主干泳道实时自动重排
    // ══════════════════════════════════════════════════════════
    const mountSlotMap = classifyMountSlots(nodes, edges, mounts);
    const slotBuckets: Record<MountSlotKey, string[]> = {
      'left-entry': [],
      'mid-ef': [],
      'mid-fb': [],
      'right-foundation': [],
      'below-function': [],
      'top-global': [],
    };
    for (const n of mountNodes) {
      const slot = mountSlotMap.get(n.id) ?? 'top-global';
      slotBuckets[slot].push(n.id);
    }
    const sortMountIds = (ids: string[]) =>
      ids.sort((a, b) => {
        const ma = metaById.get(a);
        const mb = metaById.get(b);
        if (ma?.focus !== mb?.focus) return ma?.focus ? -1 : 1;
        const layerDiff =
          (MOUNT_LAYER_ORDER[ma?.layer ?? ''] ?? 9) - (MOUNT_LAYER_ORDER[mb?.layer ?? ''] ?? 9);
        if (layerDiff !== 0) return layerDiff;
        const kindDiff =
          (MOUNT_UNIT_KIND_ORDER[ma?.unitKind ?? ''] ?? 9) -
          (MOUNT_UNIT_KIND_ORDER[mb?.unitKind ?? ''] ?? 9);
        if (kindDiff !== 0) return kindDiff;
        return (ma?.label ?? a).localeCompare(mb?.label ?? b);
      });
    (Object.keys(slotBuckets) as MountSlotKey[]).forEach((k) => sortMountIds(slotBuckets[k]));

    const trunkSpans = new Map<string, number>();
    for (const layer of layers) {
      const ids = buckets.get(layer) ?? [];
      const spanOf = (column: string[]) => column.length
        ? column.reduce((sum, id) => sum + heightOf(metaById.get(id)!) + NODE_GAP, -NODE_GAP)
        : 0;
      const span = Math.max(spanOf(ids), spanOf(before.get(layer) ?? []));
      trunkSpans.set(layer, span);
    }

    const maxTrunkSpan = Math.max(0, ...layers.map((l) => trunkSpans.get(l) ?? 0));
    const TRUNK_MIN_SPAN = 320;
    const trunkSpan = Math.max(maxTrunkSpan, TRUNK_MIN_SPAN, options?.minTrunkSpan ?? 0);

    const CORRIDOR_GAP = 72;
    const MID_COL_GAP = 64;
    const CORRIDOR_MIN_GAP = 48;
    const MID_COL_MIN_GAP = 36;

    const efCols = groupCorridorColumns(
      slotBuckets['mid-ef'],
      'entry',
      'function',
      nodes,
      edges,
      mounts,
    );
    const fbCols = groupCorridorColumns(
      slotBuckets['mid-fb'],
      'function',
      'foundation',
      nodes,
      edges,
      mounts,
    );

    const defaultGapFor = (colCount: number): number =>
      colCount > 0
        ? colCount * MOUNT_W + (colCount - 1) * MID_COL_GAP + CORRIDOR_GAP * 2
        : BAND_GAP;

    const minLaneGapFor = (colCount: number): number =>
      colCount > 0
        ? colCount * MOUNT_W + (colCount - 1) * MID_COL_MIN_GAP + CORRIDOR_MIN_GAP * 2
        : 100;

    const intraEdgeLayers = new Set<string>();
    for (const e of edges) {
      const a = metaById.get(e.from);
      const b = metaById.get(e.to);
      if (e.kind !== 'implements' && a && b && a.id !== b.id && a.layer === b.layer && VIRTUAL_TRUNK_LAYERS.has(a.layer)) {
        intraEdgeLayers.add(a.layer);
      }
    }

    const lanePadLeftOf = (layer: string): number => (intraEdgeLayers.has(layer) ? 42 : 10);
    const lanePadRightOf = (layer: string): number =>
      options?.virtualizedLayers?.has(layer) ? 18 : 10;
    const laneWidthOf = (layer: string): number =>
      NODE_W + lanePadLeftOf(layer) + lanePadRightOf(layer);

    const entryLaneW = laneWidthOf('entry');
    const fnLaneW = laneWidthOf('function');

    const gapWithInterface = (cols: number, layer: string) =>
      reserve(layer) + (reserve(layer) && cols === 0 ? 120 : defaultGapFor(cols));
    const efDefaultGap = gapWithInterface(efCols.length, 'function');
    const fbDefaultGap = gapWithInterface(fbCols.length, 'foundation');
    const efMinGap = minLaneGapFor(efCols.length) + reserve('function');
    const fbMinGap = minLaneGapFor(fbCols.length) + reserve('foundation');

    const baseEntryX =
      CROSS_START + reserve('entry') +
      (slotBuckets['left-entry'].length > 0 ? MOUNT_W + CORRIDOR_GAP : 0);
    const baseFnX = baseEntryX + NODE_W + efDefaultGap;
    const baseFoundX = baseFnX + NODE_W + fbDefaultGap;

    const dragOf = (layer: string) => options?.laneDrags?.[layer] ?? { dx: 0, dy: 0 };
    let entryLaneX = baseEntryX - lanePadLeftOf('entry') + dragOf('entry').dx;
    let fnLaneX = baseFnX - lanePadLeftOf('function') + dragOf('function').dx;
    let foundLaneX = baseFoundX - lanePadLeftOf('foundation') + dragOf('foundation').dx;

    // ★ 最小宽度硬约束：避免拖动靠近时把中间转换链挤压到上方或两边
    const activeDrag = options?.activeDragLayer;
    if (activeDrag === 'entry') {
      entryLaneX = Math.min(entryLaneX, fnLaneX - efMinGap - entryLaneW);
    } else if (activeDrag === 'function') {
      const minFn = entryLaneX + entryLaneW + efMinGap;
      const maxFn = foundLaneX - fbMinGap - fnLaneW;
      fnLaneX = Math.max(minFn, Math.min(fnLaneX, maxFn));
    } else if (activeDrag === 'foundation') {
      foundLaneX = Math.max(foundLaneX, fnLaneX + fnLaneW + fbMinGap);
    } else {
      // 静态布局兜底：从左到右确保最小间距永远满足
      if (fnLaneX < entryLaneX + entryLaneW + efMinGap) {
        fnLaneX = entryLaneX + entryLaneW + efMinGap;
      }
      if (foundLaneX < fnLaneX + fnLaneW + fbMinGap) {
        foundLaneX = fnLaneX + fnLaneW + fbMinGap;
      }
    }

    const actualEntryX = entryLaneX + lanePadLeftOf('entry');
    const actualFnX = fnLaneX + lanePadLeftOf('function');
    const actualFoundX = foundLaneX + lanePadLeftOf('foundation');

    interface LaneBox {
      x: number;
      y: number;
      w: number;
      h: number;
      right: number;
      bottom: number;
      cx: number;
      cy: number;
    }

    const placeTrunkColumn = (layer: string, colX: number, colDy: number): LaneBox => {
      const ids = buckets.get(layer) ?? [];
      const span = ids.reduce((total, id) => total + heightOf(metaById.get(id)!) + NODE_GAP, -NODE_GAP);
      const pinTop = options?.virtualizedLayers?.has(layer);
      let y = CROSS_START + (pinTop ? 0 : (trunkSpan - span) / 2) + colDy;
      for (const id of ids) {
        positions.set(id, { x: colX, y });
        y += heightOf(metaById.get(id)!) + NODE_GAP;
      }
      const padL = lanePadLeftOf(layer);
      const laneW = laneWidthOf(layer);
      const laneX = colX - padL;
      const laneY = CROSS_START - 28 + colDy;
      // Centre each interface on its implementations, then pack shared
      // corridors without intersecting the next card or the upper shelf.
      const targets = (before.get(layer) ?? []).map(id => {
        const centers = owners.get(id)!.flatMap(owner => {
          const pos = positions.get(owner);
          return pos ? [pos.y + heightOf(metaById.get(owner)!) / 2] : [];
        });
        const cy = centers.length ? (Math.min(...centers) + Math.max(...centers)) / 2
          : CROSS_START + colDy + trunkSpan / 2;
        return { id, cy, h: heightOf(metaById.get(id)!) };
      }).sort((a, b) => a.cy - b.cy || a.id.localeCompare(b.id));
      let floor = CROSS_START + colDy;
      let remaining = targets.reduce((sum, card) => sum + card.h + NODE_GAP, -NODE_GAP);
      for (const { id, cy, h } of targets) {
        const top = Math.min(Math.max(floor, cy - h / 2), CROSS_START + colDy + trunkSpan - remaining);
        positions.set(id, { x: laneX - NODE_W - 64, y: top });
        floor = top + h + NODE_GAP;
        remaining -= h + NODE_GAP;
      }
      const laneH = trunkSpan + 38;
      if (
        trunkNodes.length > 0 &&
        CORE_TRUNK_SLOTS.includes(layer as (typeof CORE_TRUNK_SLOTS)[number])
      ) {
        lanes.push({
          layer,
          label: LANE_LABELS[layer] ?? layer,
          x: laneX,
          y: laneY,
          w: laneW,
          h: laneH,
          empty: ids.length === 0,
        });
      }
      return {
        x: laneX,
        y: laneY,
        w: laneW,
        h: laneH,
        right: laneX + laneW,
        bottom: laneY + laneH,
        cx: laneX + laneW / 2,
        cy: laneY + laneH / 2,
      };
    };

    const entryBox = placeTrunkColumn('entry', actualEntryX, dragOf('entry').dy);
    const fnBox = placeTrunkColumn('function', actualFnX, dragOf('function').dy);
    const foundBox = placeTrunkColumn('foundation', actualFoundX, dragOf('foundation').dy);

    // 额外主干层（如 table）紧接基础层右侧
    const extraTrunkLayers = layers.filter(
      (l) => !CORE_TRUNK_SLOTS.includes(l as (typeof CORE_TRUNK_SLOTS)[number]),
    );
    let extraX =
      foundBox.right +
      (slotBuckets['right-foundation'].length > 0
        ? CORRIDOR_GAP + MOUNT_W + BAND_GAP
        : BAND_GAP);
    for (const extraLayer of extraTrunkLayers) {
      placeTrunkColumn(extraLayer, extraX, 0);
      extraX += NODE_W + BAND_GAP;
    }

    // ── 通用竖排放置（无泳道框，卡片居中于目标垂直位置，返回实际上下包络）──
    let topBarrierY = Math.min(entryBox.y, fnBox.y, foundBox.y);
    let bottomBarrierY = Math.max(entryBox.bottom, fnBox.bottom, foundBox.bottom);
    const placeVerticalColumn = (ids: string[], colX: number, centerY: number) => {
      if (!ids.length) return;
      const totalH = ids.reduce(
        (sum, id) => sum + mountHeightOf(metaById.get(id)!) + MOUNT_ROW_GAP,
        -MOUNT_ROW_GAP,
      );
      let y = centerY - totalH / 2;
      topBarrierY = Math.min(topBarrierY, y);
      for (const id of ids) {
        const h = mountHeightOf(metaById.get(id)!);
        positions.set(id, { x: colX, y });
        y += h + MOUNT_ROW_GAP;
      }
      bottomBarrierY = Math.max(bottomBarrierY, y - MOUNT_ROW_GAP);
    };

    // ── 通用横向网格平铺（用于上方全局区与下方功能附属区）──
    const placeHorizontalShelf = (
      ids: string[],
      centerX: number,
      baseY: number,
      dirY: -1 | 1,
      maxPerRow: number,
    ): number => {
      if (!ids.length) return baseY;
      const rows: string[][] = [];
      for (let i = 0; i < ids.length; i += maxPerRow) {
        rows.push(ids.slice(i, i + maxPerRow));
      }
      let yCursor = baseY;
      for (const row of rows) {
        const rowH = Math.max(...row.map((id) => mountHeightOf(metaById.get(id)!)));
        const rowW = row.length * MOUNT_W + (row.length - 1) * MOUNT_GRID_GAP;
        let xCursor = centerX - rowW / 2;
        const rowY = dirY === -1 ? yCursor - rowH : yCursor;
        for (const id of row) {
          const h = mountHeightOf(metaById.get(id)!);
          const itemY = dirY === -1 ? rowY + (rowH - h) : rowY;
          positions.set(id, { x: xCursor, y: itemY });
          xCursor += MOUNT_W + MOUNT_GRID_GAP;
        }
        yCursor = dirY === -1 ? rowY - MOUNT_ROW_GAP : rowY + rowH + MOUNT_ROW_GAP;
      }
      return yCursor;
    };

    // 1. 仅入口 -> 紧贴入口泳道左侧
    placeVerticalColumn(
      slotBuckets['left-entry'],
      entryBox.x - reserve('entry') - CORRIDOR_GAP - MOUNT_W,
      entryBox.cy,
    );

    // 2. 仅基础 -> 紧贴基础泳道右侧
    placeVerticalColumn(
      slotBuckets['right-foundation'],
      foundBox.right + CORRIDOR_GAP,
      foundBox.cy,
    );

    // 3. 入口+功能 / 功能+基础 -> 按实际链路列数 N 在两泳道之间均匀居中展开（受最小宽度保护，绝不被挤飞）
    const placeCorridorColumns = (cols: string[][], boxA: LaneBox, boxB: LaneBox) => {
      if (cols.length === 0) return;
      const gapW = boxB.x - boxA.right;
      const colCount = cols.length;
      const availForGaps = Math.max(0, gapW - colCount * MOUNT_W);
      // 尽量按默认间距（走廊 72 / 列间 64）居中，拉窄时按比例平滑收紧至最小间距
      const defaultTotal =
        colCount * MOUNT_W + (colCount - 1) * MID_COL_GAP + CORRIDOR_GAP * 2;
      let colGap = MID_COL_GAP;
      let startX: number;
      if (gapW >= defaultTotal) {
        const blockW = colCount * MOUNT_W + (colCount - 1) * colGap;
        startX = boxA.right + (gapW - blockW) / 2;
      } else {
        const totalSlots = colCount + 1;
        const unitGap = availForGaps / totalSlots;
        colGap = Math.max(MID_COL_MIN_GAP, Math.min(MID_COL_GAP, unitGap));
        const blockW = colCount * MOUNT_W + (colCount - 1) * colGap;
        startX = boxA.right + (gapW - blockW) / 2;
      }
      const midY = (boxA.cy + boxB.cy) / 2;
      cols.forEach((colIds, idx) => {
        const colX = startX + idx * (MOUNT_W + colGap);
        placeVerticalColumn(colIds, colX, midY);
      });
    };

    placeCorridorColumns(efCols, entryBox, { ...fnBox, x: fnBox.x - reserve('function') });
    placeCorridorColumns(fbCols, fnBox, { ...foundBox, x: foundBox.x - reserve('foundation') });

    // 4. 仅功能 -> 紧跟功能泳道正下方（同时避开两侧/中间长竖列的底部包络）
    placeHorizontalShelf(
      slotBuckets['below-function'],
      fnBox.cx,
      Math.max(fnBox.bottom, bottomBarrierY) + MOUNT_ROW_OFFSET,
      1,
      3,
    );

    // 5. 三层/全局 -> 居中于当前三层泳道整体外包络正上方
    const allMinX = Math.min(entryBox.x, fnBox.x, foundBox.x);
    const allMaxX = Math.max(entryBox.right, fnBox.right, foundBox.right);
    placeHorizontalShelf(
      slotBuckets['top-global'],
      (allMinX + allMaxX) / 2,
      topBarrierY - MOUNT_ROW_OFFSET,
      -1,
      4,
    );
  } else {
  // ── 纵向模式（保留原有主干 + 左右挂载布局）──
  const splitForInterfaces = before.size > 0 || !!options?.contractLayers?.size;
  const bandSpan = new Map<string, number>();
  for (const layer of layers) {
    const ids = buckets.get(layer)!;
    const count = Math.max(before.get(layer)?.length ?? 0, ids.length);
    const span = count ? count * (NODE_W + NODE_GAP) - NODE_GAP : 0;
    bandSpan.set(layer, span);
  }

  const maxSpan = Math.max(0, ...layers.map((l) => bandSpan.get(l)!));
  const TRUNK_MIN_SPAN = 320;
  const trunkSpan = Math.max(maxSpan, TRUNK_MIN_SPAN, options?.minTrunkSpan ?? 0);

  let offset = CROSS_START;
  const bandRange = new Map<string, { lo: number; hi: number }>();
  const slotLayers =
    trunkNodes.length > 0
      ? [
          ...CORE_TRUNK_SLOTS,
          ...layers.filter((l) => !CORE_TRUNK_SLOTS.includes(l as (typeof CORE_TRUNK_SLOTS)[number])),
        ]
      : [];

  for (const layer of slotLayers) {
    const ids = buckets.get(layer) ?? [];
    const row = before.get(layer) ?? [];
    const maxHeight = (items: string[]) => items.reduce(
      (h, id) => Math.max(h, heightOf(metaById.get(id)!)), NODE_H,
    );
    const placeRow = (items: string[]) => items.forEach((id, i) => {
      const along = -trunkSpan / 2 + (i + 0.5) * (trunkSpan / items.length);
      positions.set(id, { x: CROSS_START + along, y: offset });
    });
    if (reserve(layer)) {
      placeRow(row);
      offset += maxHeight(row) + 72;
    }
    placeRow(ids);
    const bandHeight = splitForInterfaces ? maxHeight(ids) : NODE_H;
    bandRange.set(layer, { lo: offset, hi: offset + bandHeight });
    if (CORE_TRUNK_SLOTS.includes(layer as (typeof CORE_TRUNK_SLOTS)[number])) {
      lanes.push({
        layer,
        label: LANE_LABELS[layer] ?? layer,
        x: CROSS_START - 12 - (splitForInterfaces ? (trunkSpan + NODE_W) / 2 : 0),
        y: offset - 22,
        w: trunkSpan + 24,
        h: bandHeight + 32,
        empty: ids.length === 0,
      });
    }
    offset += bandHeight + BAND_GAP;
  }

  // ══════════════════════════════════════════════════════════
  // ★★★★ v28：**主干的实际横截面范围**
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 用途：支撑层挂载行要排在**主干下方**，
  //     数据体挂载行要排在**主干上方**。
  //
  //   ★ 为什么不能用 `CROSS_START + maxSpan`：
  //     `maxSpan` 是「所有带里最大的那条带的高度」，
  //     而每条带是在总跨度里**居中**的 ——
  //     实际的主干范围可能是 `[CROSS_START + (maxSpan - span)/2, ...]`。
  //     直接用 `CROSS_START + maxSpan` 会把支撑行排得**太靠上**，
  //     压在别的带的节点上 ❌
  //
  //   ★ 所以这里直接量**实际坐标** —— 主干节点的最上/最下边。
  const trunkExtent = (() => {
    let lo = Infinity;
    let hi = -Infinity;
    for (const [id, pos] of positions) {
      const meta = metaById.get(id);
      if (!meta || isMountLayer(meta.layer)) continue;
      const size = direction === 'horizontal' ? heightOf(meta) : NODE_W;
      const start = direction === 'horizontal' ? pos.y : pos.x;
      lo = Math.min(lo, start);
      hi = Math.max(hi, start + size);
    }
    if (!Number.isFinite(lo)) return { lo: CROSS_START, hi: CROSS_START };
    return { lo, hi };
  })();
  /** 主干最下边 —— 支撑层挂载行的基准。 */
  const trunkBottom = trunkExtent.hi;
  /** 主干最上边 —— 数据体挂载行的基准。 */
  const trunkTop = trunkExtent.lo;

  /**
   * ★ 主干在**横截轴**上的中心 —— 用来判断「往外」是哪边。
   *
   *   ★ 数据体行在主干**上方/左侧** → 往外 = 减小 cross
   *   ★ 支撑层行在主干**下方/右侧** → 往外 = 增大 cross
   */
  const trunkCrossCenter = (trunkTop + trunkBottom) / 2;

  /**
   * ★★★★ v35：**每一段自己的主干横截面范围**
   *
   * ★ key = 层（`entry` / `function` / `foundation`）
   * ★ value = `{ lo, hi }` —— 该段主干节点占据的**横截面**区间
   *
   * ★ v35 的关键修正：
   *   v29 这里量的是「该段**节点内容**的实际上下边界」，
   *   于是入口段（1 个节点）只有几十 px 高、
   *   功能段（20 个节点）有上千 px 高 ——
   *   两段的挂载行**基准线差了上千 px**，
   *   挂载框会被甩到画布两端 ❌
   *
   *   ★ v35：既然 v35 已经让三层**等高居中**，
   *     那每一段的 cross 范围就是**同一个** `[CROSS_START, CROSS_START + trunkSpan]`。
   *     ⇒ 三段共用一条基线 → 挂载框在同一高度带里排布 ✅
   *     ⇒ 同时「谁的段」由**推进方向**（x）区分 —— 语义不丢 ✅
   */
  const zoneExtent = new Map<string, { lo: number; hi: number }>();
  for (const layer of buckets.keys()) {
    // ★ 主干统一跨度 —— 三段共用
    zoneExtent.set(layer, {
      lo: CROSS_START,
      hi: CROSS_START + trunkSpan,
    });
  }

  // 鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲
  // 鈽呪槄鈽?v28锛氭寕杞借妭鐐圭殑浣嶇疆 鈥斺€?**妯垏鎽嗗紑**
  // 鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲
  //
  // 鈽?鐢ㄦ埛鍘熻瘽锛?
  //   銆屾敮鎾戝眰銆佹暟鎹綋鍦ㄧ敾甯冧腑鏄剧ず鏄湪瀵瑰簲閾捐矾浣嶇疆妯垏鎽嗗紑锛?
  //     涓嶆槸鍦ㄥ熀纭€灞傚悗闈紝鑰屾槸鍦ㄩ摼璺殑涓よ竟锛?
  //     姣斿鏁版嵁浣撳湪涓婅竟锛屾敮鎾戝眰鍦ㄤ笅鏂广€?
  //
  // 鈽?v27 鍙婁箣鍓嶇殑瀹炵幇锛堜袱涓瘺鐥咃級锛?
  //   鈶?鏁版嵁浣撹惤鍦ㄣ€屼笂娓?鈫?涓嬫父銆嶈繛绾夸腑鐐癸紝鍐嶆部妯埅闈?*寰€涓?*鍋?鈥斺€?
  //      妯悜妯″紡涓嬪氨鏄€屽帇鍦ㄩ摼璺腑闂淬€嶏紝鐢氳嚦鎺夊埌涓嬩竴鏉″甫閲屻€?
  //   鈶?鏀拺灞傝惤鍦ㄥ涓荤殑**鍙宠竟**锛堟í鍚戞ā寮忥級鈥斺€?
  //      閭ｆ鏄€屼笅涓€鏉″甫銆嶇殑鏂瑰悜锛岀瓑浜庢妸鏀拺灞傛帓鍒颁簡鍩虹灞傚悗闈?鉂?
  //
  // 鈽?v28 鐨勫仛娉?鈥斺€?鎶婁袱涓煙鍒嗗埌涓诲共**涓や晶**锛?
  //
  //     妯悜妯″紡锛堟帹杩涙柟鍚?= x锛屾í鎴潰 = y锛?
  //       路 鏁版嵁浣?鈫?涓诲共**涓婃柟**涓€琛岋紙y 璐熸柟鍚戯級
  //       路 鏀拺灞?鈫?涓诲共**涓嬫柟**涓€琛岋紙y 姝ｆ柟鍚戯級
  //
  //     绾靛悜妯″紡锛堟帹杩涙柟鍚?= y锛屾í鎴潰 = x锛?
  //       路 鏁版嵁浣?鈫?涓诲共**宸︿晶**涓€鍒楋紙x 璐熸柟鍚戯級
  //       路 鏀拺灞?鈫?涓诲共**鍙充晶**涓€鍒楋紙x 姝ｆ柟鍚戯級
  //
  // 鈽?鎸傝浇鐨?*鎺ㄨ繘鏂瑰悜浣嶇疆**浠嶇劧瀵瑰簲銆岄摼璺殑鍝竴娈点€嶏細
  //   路 鏁版嵁浣?鈫?銆屼笂娓?鈫?涓嬫父銆嶈繖娈电殑涓偣
  //   路 鏀拺灞?鈫?瀹夸富鎵€鍦ㄧ殑浣嶇疆
  //   涔熷氨鏄锛?*妯悜浣嶇疆 = 鎸傚湪鍝竴娈?*锛?*鎺掑竷鏂瑰悜 = 妯垏鍦ㄥ摢涓€渚?*銆?

  /** 鎸傝浇椤?鈥斺€?璁板綍瀹冩寕鍦ㄥ摢锛堟帹杩涙柟鍚戝潗鏍囷級銆?*/
  interface MountItem {
    unitId: string;
    /** 沿推进方向的位置（锚点）。 */
    anchor: number;
  }

  const dataItems: MountItem[] = [];
  // ★★★ v33：支撑层分成两个去处（跟着数据体的 / 其余的）——
  //   变量在下面声明（要先算出「谁跟着谁」才知道去哪儿）

  /**
   * ★ 节点的宽度 —— 用来算挂载锚点（中心点）。
   *
   * ★ `positions` 只存 `{x, y}`（渲染时要的最小信息），
   *   所以宽度要另外查 —— 主干节点一律 `NODE_W`，挂载节点一律 `MOUNT_W`。
   */
  const widthOf = (id: string): number => {
    const meta = metaById.get(id);
    if (!meta) return NODE_W;
    return isMountLayer(meta.layer) ? MOUNT_W : NODE_W;
  };

  /**
   * ★★★★ v28：**类 id → 方法节点 id** 的解析。
   *
   * ★ 为什么需要：
   *   方法级视图里，**节点**是方法级的（`X#toVOList`），
   *   而**挂载点的 unitId** 是类级的（`X`）——
   *   两者对不上，挂载就找不到对应的框。
   *
   * ★ 真实场景：
   *   节点   `backend:java:AgentConversationConverter#toVOList`
   *   挂载   `{ unitId: 'backend:java:AgentConversationConverter', ... }`
   *
   * ★ 规则：按 `类 id + '#'` 前缀找**唯一**匹配的方法节点。
   *   找到多个就放弃（不猜）—— 宁可少一条线，也不能挂错。
   */
  // ★ `methodNodeOf` / `mountNodeIdOf` 已提前定义在函数顶部供横向与纵向共用

  /**
   * ★★★ v28：把挂载的锚点**解析到主干节点**上。
   *
   * ★ 为什么需要这一步：
   *   挂载的 `host` / `from` / `to` 有可能指向**另一个挂载节点**
   *   （比如「数据体 → 支撑层的方法」这种链式引用）——
   *   而挂载节点自己不在主干带里，它的 x 是**横切排出来的**，
   *   拿它当锚点会把挂载推到很偏的地方（v27 的老毛病）。
   *
   * ★ 规则（按优先级）：
   *   ① 指向的节点在主干带里 → 直接用它
   *   ② 指向的节点是挂载节点 → 顺着它的 host/from/to **再找一层**主干节点
   *   ③ 还是找不到 → 退到**边的另一端**：
   *      「谁调用了它」或「它调用了谁」——
   *      那个端点通常在主干上（真实工程里就是这样：
   *      `PoolService` 调 `PoolConverter.toVO()`，
   *      而 `PoolConverter` 自己的 host 就是它自己）。
   *   ④ 再找不到 → undefined（走孤儿兜底）
   */
  /**
   * ★★★★ v29：**锚点必须取「推进方向」上的坐标** ★★★★
   *
   *   ★ 旧实现永远返回 `pos.x + w/2` —— 那只对**横向**成立。
   *     纵向模式下推进方向是 **y**，
   *     返回 x 会让所有挂载的锚点都变成「横截面坐标」——
   *     于是六区分段完全失效（所有挂载都挤在同一段），
   *     纵向就会退化成「串成一长排」❌
   *
   *   ★ 现在按 direction 取对应轴。
   */
  const anchorOf = (id: string): number => {
    const pos = positions.get(id)!;
    return direction === 'horizontal'
      ? pos.x + widthOf(id) / 2
      : pos.y + NODE_H / 2;
  };

  const trunkAnchorOf = (
    id: string | undefined,
    seen: Set<string> = new Set(),
  ): number | undefined => {
    if (!id) return undefined;
    // ★ 防环 —— 挂载可能指向自己（`PoolConverter` 的 host 就是它自己）
    if (seen.has(id)) return undefined;
    seen.add(id);

    // ── 直接命中主干 ──
    const meta = metaById.get(id);
    const pos = positions.get(id);
    if (meta && pos && !isMountLayer(meta.layer)) {
      return anchorOf(id);
    }

    // ── ★ v28：类 id → 方法节点 id ──
    //
    //   方法级视图里，节点是方法级的（`X#toVOList`），
    //   而挂载的 host/from/to 有时是类级的（`X`）——
    //   直接查表查不到，得先换成方法节点 id。
    if (!id.includes('#')) {
      const methodNode = methodNodeOf(id);
      if (methodNode) {
        const m2 = metaById.get(methodNode);
        const p2 = positions.get(methodNode);
        if (m2 && p2 && !isMountLayer(m2.layer)) {
          return anchorOf(methodNode);
        }
      }
    }

    // ── 指向挂载节点 → 顺着它再找一层主干 ──
    const mount = mounts.find((m) => m.unitId === id);
    if (mount) {
      const viaHost = trunkAnchorOf(mount.host, seen);
      if (viaHost !== undefined) return viaHost;
      const viaFrom = trunkAnchorOf(mount.from, seen);
      if (viaFrom !== undefined) return viaFrom;
      const viaTo = trunkAnchorOf(mount.to, seen);
      if (viaTo !== undefined) return viaTo;
    }

    // ── ★ v28：退到**边的另一端** ──
    //
    //   「谁调用了它」或「它调用了谁」——
    //   那个端点通常在主干上。
    //
    //   ★ 真实场景：
    //     `PoolService` ──调用──> `PoolConverter#toVO`
    //     而 `PoolConverter` 的 mount host 恰恰是**它自己** ——
    //     顺着 host/from/to 找不到主干，只能从边找。
    for (const e of edges) {
      const other = e.from === id ? e.to : e.to === id ? e.from : undefined;
      if (!other) continue;
      const otherMeta = metaById.get(other);
      const otherPos = positions.get(other);
      if (otherMeta && otherPos && !isMountLayer(otherMeta.layer)) {
        return anchorOf(other);
      }
    }
    return undefined;
  };

  // 聚合所有关联，不再用「最上游的一条」替代多方使用关系。
  // Set 按节点去重，避免重复的方法挂载改变布局权重。
  const trunkRefs = new Map<string, Set<string>>();
  const supportData = new Map<string, Set<string>>();
  const addTrunkRef = (unitId: string, ref: string): void => {
    const refs = trunkRefs.get(unitId) ?? new Set<string>();
    refs.add(ref);
    trunkRefs.set(unitId, refs);
  };
  const relate = (rawId: string, rawRef: string): void => {
    const id = mountNodeIdOf(rawId);
    const ref = mountNodeIdOf(rawRef);
    const node = metaById.get(id);
    const other = metaById.get(ref);
    if (!node || !other || !isMountLayer(node.layer)) return;
    if (!isMountLayer(other.layer)) addTrunkRef(id, ref);
    if (node.layer === 'data' && other.layer === 'support') {
      const related = supportData.get(ref) ?? new Set<string>();
      related.add(id);
      supportData.set(ref, related);
    }
  };
  for (const m of mounts) {
    for (const ref of [m.host, m.from, m.to]) {
      if (!ref) continue;
      relate(m.unitId, ref);
      relate(ref, m.unitId);
    }
  }
  for (const e of edges) {
    relate(e.from, e.to);
    relate(e.to, e.from);
  }
  const mean = (values: number[]): number | undefined =>
    values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : undefined;
  const directAnchorOf = (id: string): number | undefined =>
    mean([...(trunkRefs.get(id) ?? [])].sort().map(anchorOf));

  // 直接参与主干的数据优先留在上方；仅与支撑相关的数据随后随局部组定位。
  for (const m of dataMounts) {
    const aCenter = trunkAnchorOf(m.from);
    const bCenter = trunkAnchorOf(m.to);
    const hCenter = aCenter === undefined && bCenter === undefined ? trunkAnchorOf(m.host) : undefined;
    if (aCenter === undefined && bCenter === undefined && hCenter === undefined) continue;
    const anchor = aCenter !== undefined && bCenter !== undefined
      ? (aCenter + bCenter) / 2
      : (aCenter ?? bCenter ?? hCenter)!;
    dataItems.push({ unitId: mountNodeIdOf(m.unitId), anchor });
  }
  // 同一数据体仍只画一个框，但保留最早的直接链路作为视觉归属；
  // 其它关联由 trunkRefs/supportData 继续参与转换局部组定位。
  const firstDataAnchor = new Map<string, number>();
  for (const item of dataItems) {
    const current = firstDataAnchor.get(item.unitId);
    if (current === undefined || item.anchor < current) firstDataAnchor.set(item.unitId, item.anchor);
  }
  for (let index = dataItems.length - 1; index >= 0; index--) {
    const item = dataItems[index]!;
    item.anchor = firstDataAnchor.get(item.unitId)!;
    if (dataItems.findIndex((candidate) => candidate.unitId === item.unitId) !== index) {
      dataItems.splice(index, 1);
    }
  }

  // ★★★ v33：**支撑层的两个去处** ──
  //   · `supportBesideItems` —— 跟着某个数据体的（排到数据体那一侧）
  //   · `supportBelowItems`  —— 其余的（排在主干下方）
  let supportBesideItems: MountItem[] = [];
  let supportBelowItems: MountItem[] = [];

  // ── ② 支撑层 —— 锚在宿主上 ──
  //
  // ★★★ v33：**支撑层要跟着「它加工的数据体」走** ★★★
  // ══════════════════════════════════════════════════════════
  //
  // ★ 问题（用户反馈）：
  //   「有的绿色线条指向支撑层，是不是有的数据体是支撑层 convert 处理的」
  //   —— 用户自己也察觉到了：**支撑层和数据体是一伙的**，
  //   不该被分到两个大区（数据体在上、支撑层在下）❌
  //
  // ★ 旧实现：支撑层的锚点**只**来自 `host` ——
  //   于是 `convert` 和它加工的 `XxxVO` 落在**不同的区**，
  //   视觉上「不相关」，但语义上它们是**一对** ❌
  //
  // ★ 新做法（**纯数据驱动**，不认名字）：
  //   ① 建「数据体 → 锚点」索引
  //   ② 某个支撑层如果出现在某个数据体的
  //      `host` / `from` / `to` 里 → 它的锚点**跟那个数据体**走
  //   ③ 多个数据体都指向它 → 取**最靠上游**的那个（同一口径）
  //
  // ★ 这样 `convert` 和它加工的数据体落在**同一个区** ——
  //   「这俩是一伙的」一眼看得出来 ✅
  {
    const supportFollowsData = new Map<string, number>();
    for (const [supportId, related] of supportData) {
      const anchors = [...related].sort()
        .map(directAnchorOf)
        .filter((anchor): anchor is number => anchor !== undefined);
      const hostAnchor = directAnchorOf(supportId);
      // 调用方和直接使用的数据共同决定位置，不因某个上游 DTO 把转换器拉走。
      if (hostAnchor !== undefined) anchors.push(hostAnchor);
      const anchor = mean(anchors);
      if (anchor !== undefined) supportFollowsData.set(supportId, anchor);
    }

    // ★★★ v33：**跟着数据体的支撑层 → 排到数据体那一侧** ★★★
    //
    //   ★ 为什么：
    //     数据体在上、支撑层在下的**硬编码分区**，
    //     让「convert 加工 XxxVO」这对关系**跨了主干** ——
    //     要跨过整条主干才能看到它们是一对 ❌
    //
    //   ★ 新做法：
    //     凡是**跟着某个数据体**的支撑层，
    //     直接排到**数据体那一侧**（上方），
    //     并且**紧挨着**那个数据体 ——
    //     「这俩是一伙的」不用看线就知道 ✅
    //
    //   ★ 剩下的支撑层（纯工具 / 配置）→ 仍然排在**下方**，
    //     保持「挂在链路上」的原语义 ✅
    const supportBeside: MountItem[] = [];
    const supportBelow: MountItem[] = [];

    for (const node of mountNodes.filter((n) => n.layer === 'support')) {
      const follows = supportFollowsData.get(node.id);
      const anchor = follows ?? directAnchorOf(node.id) ?? trunkAnchorOf(node.id);
      if (anchor === undefined) continue;
      (follows === undefined ? supportBelow : supportBeside).push({ unitId: node.id, anchor });
    }

    // ★ 跟着数据体的支撑层 → 排到**数据体那一侧** ✅
    //   （横向模式 = 上方；纵向模式 = 左侧）
    // ★ 其余支撑层 → 主干**下方**
    //
    // ★ 注意：真正的 `placeMounts` 调用放在**后面** ——
    //   `placeMounts` 是个 `const` 箭头函数，
    //   在它定义之前调用会踩 TDZ ❌
    supportBesideItems = supportBeside;
    supportBelowItems = supportBelow;
  }

  /**
   * ★★★ v29：支撑层同样**去重** —— 同一个框只排一次 ★★★
   *
   * ★ 支撑层也可能有多条挂载记录
   *   （同一个 util 被多个方法用 —— 各有一条记录）。
   * ★ 取**最靠上游**的那条（和数据体一个口径）。
   *
   * ★★★ v33：**两个去处各自去重** ★★★
   *   （同一个框只会出现在其中一个去处里）
   */
  {
    const dedupe = (items: MountItem[]): void => {
      const firstAnchor = new Map<string, number>();
      for (const it of items) {
        const cur = firstAnchor.get(it.unitId);
        if (cur === undefined || it.anchor < cur) {
          firstAnchor.set(it.unitId, it.anchor);
        }
      }
      for (const it of items) {
        it.anchor = firstAnchor.get(it.unitId)!;
      }
      const seen = new Set<string>();
      for (let i = items.length - 1; i >= 0; i--) {
        const id = items[i]!.unitId;
        if (seen.has(id)) {
          items.splice(i, 1);
        } else {
          seen.add(id);
        }
      }
    };
    dedupe(supportBesideItems);
    dedupe(supportBelowItems);
  }

  // 只在支撑处理中出现的数据体，与关联支撑节点同侧、同组。
  // 若同一数据体关联多个支撑，取这些支撑的平均位置，仍只绘制一次。
  const lowerDataItems: MountItem[] = [];
  const placedData = new Set(dataItems.map((item) => item.unitId));
  for (const node of mountNodes.filter((n) => n.layer === 'data')) {
    if (placedData.has(node.id)) continue;
    const partners = [...supportBesideItems, ...supportBelowItems]
      .filter((item) => supportData.get(item.unitId)?.has(node.id));
    const anchor = mean(partners.map((item) => item.anchor)) ?? trunkAnchorOf(node.id);
    if (anchor === undefined) continue;
    const upper = partners.some((item) => supportBesideItems.includes(item));
    (upper || !partners.length ? dataItems : lowerDataItems).push({ unitId: node.id, anchor });
  }

  /**
   * ★★★ v29：**六区分段** —— 挂载框落在哪一段。
   *
   * ★ 判据：**离哪个主干带最近** —— 而不是「落在哪个区间里」。
   *
   *   ★ 为什么用「最近」：
   *     带与带之间有 `BAND_GAP`（96px）的空隙，
   *     空隙里的锚点**不属于任何一段** ——
   *     用区间判定会漏掉它们（v29 初版的 bug）。
   *     用「最近」判定，空隙里的锚点会归到**相邻的段** ✅
   *
   * ★ 返回值：该段的标识（层的 lo 值）。
   * ★ 找不到任何主干带 → undefined（走整行排布兜底）。
   */
  const segmentOf = (
    anchor: number,
  ): { lo: number; hi: number; layer: string } | undefined => {
    let best: { lo: number; hi: number; layer: string } | undefined;
    let bestDist = Infinity;
    for (const layer of ['entry', 'function', 'foundation']) {
      const r = bandRange.get(layer);
      if (!r) continue;
      // ★ 到该带**中心**的距离
      const center = (r.lo + r.hi) / 2;
      const dist = Math.abs(anchor - center);
      if (dist < bestDist) {
        bestDist = dist;
        best = { ...r, layer };
      }
    }
    return best;
  };

  /**
   * ★★★★ v35：**列池状态** —— 同一个「口袋」里的所有挂载**共享**。
   *
   * ★ 为什么必须共享：
   *   数据体和「跟着数据体的支撑层」都在**同一侧**（上/左）——
   *   若它们各自独立选列 → 会选到**同一个列** → 框重叠 ❌
   *   共享后 → 支撑层自动排到数据体**没占用的列**或**下一排** ✅
   */
  interface ColumnPool {
    /** 所有可用的列心（推进方向坐标）。 */
    columns: number[];
    /** 已占用的列。 */
    used: Set<number>;
    /** 列 → 已放框数（决定排号）。 */
    rows: Map<number, number>;
    /** 网格的推进方向尺寸（列宽）。 */
    alongSize: number;
    /**
     * ★ v35：这个口袋里**最高的框**（横截面尺寸）—— 决定「排」的步进。
     *
     * ★ 必须是**口袋级**而不是**调用级**：
     *   数据体和支撑层共享上口袋，若各算各的步进，
     *   同一列上「数据体第 2 排」和「支撑层第 1 排」会撞在一起 ❌
     */
    crossSize: number;
  }

  /**
   * ★ 构建列池 —— 三条带共享的网格槽位。
   *
   * ★ 用**带间空隙**扩列 —— 带的推进方向区间是 `[lo, hi]`，
   *   但相邻带之间有 `BAND_GAP`（96px）的空隙，
   *   那段空隙**正好可以放一列** → 每条带能放 2 列 ✅
   */
  const buildColumnPool = (items: MountItem[]): ColumnPool => {
    const alongGap = MOUNT_GRID_GAP;

    // ── 全局网格的「列宽」——
    //   横向模式：所有挂载框宽度固定 MOUNT_W → 列宽统一 ✅
    //   纵向模式：高度可变 → 取最大值（保守，保证不重叠）
    const alongSize = (() => {
      if (direction === 'horizontal') return MOUNT_W;
      let mx = MOUNT_H;
      for (const it of items) {
        const meta = metaById.get(it.unitId);
        mx = Math.max(mx, meta ? mountHeightOf(meta) : MOUNT_H);
      }
      return mx;
    })();

    const columns: number[] = [];
    const segs = [...bandRange.entries()]
      .map(([l, r]) => ({ layer: l, lo: r.lo, hi: r.hi }))
      .sort((a, b) => a.lo - b.lo);
    for (const s of segs) {
      const len = Math.abs(s.hi - s.lo);
      // ── 本段能放几列 ──
      const cols = Math.max(
        1,
        Math.floor((len + alongGap) / (alongSize + alongGap)),
      );
      for (let i = 0; i < cols; i++) {
        columns.push(s.lo + alongSize / 2 + i * (alongSize + alongGap));
      }
      // ★ 带**右边**的空隙 → 还能再放一列（借给邻段用）★★
      const gapCols = Math.max(
        0,
        Math.floor((BAND_GAP + alongGap) / (alongSize + alongGap)),
      );
      for (let i = 0; i < gapCols; i++) {
        columns.push(
          s.hi + alongSize / 2 + alongGap + i * (alongSize + alongGap),
        );
      }
    }
    // ★ 按位置排序 —— 列池是**有序**的，方便「就近借用」
    columns.sort((a, b) => a - b);

    // ★★★ v35：这个口袋里**最高的框**（横截面尺寸）—— 决定「排」的步进
    //
    //   ★ 为什么按**最大值**而不是各自高度累加：
    //     同一排里的框**高度可能不同**（有的数据体有字段、有的没有）。
    //     若按各自高度累加，下一排的起点就不统一 → 排与排之间会错位 ❌
    //     用最大值 → 每一排的基线**整齐对齐** → 视觉上是真正的「几排」✅
    //
    //   ★ 横向模式：横截面 = y → 取最大高度
    //   ★ 纵向模式：横截面 = x → 宽度固定 MOUNT_W → 用 MOUNT_W
    const crossSize = (() => {
      if (direction !== 'horizontal') return MOUNT_W;
      let mx = MOUNT_H;
      for (const it of items) {
        const meta = metaById.get(it.unitId);
        mx = Math.max(mx, meta ? mountHeightOf(meta) : MOUNT_H);
      }
      return mx;
    })();

    return {
      columns,
      used: new Set<number>(),
      rows: new Map<number, number>(),
      alongSize,
      crossSize,
    };
  };

  const placeMounts = (
    items: MountItem[],
    side: '-' | '+',
    base: number,
    pool: ColumnPool,
  ): void => {
    if (!items.length) return;

    // ══════════════════════════════════════════════════════════
    // ★★★ v29：**按段分组** —— 「靠近对应的入口 / 功能 / 基础层」
    // ══════════════════════════════════════════════════════════
    //
    //   ★ 用户原话：
    //     「围绕链条，有左上/下，中上/下，右上/下，
    //       尽量将数据体和支撑层靠近对应的入口、功能、基础层，
    //       不要串在一起」
    //
    //   ★ 做法：
    //     ① 按 `anchor` **最近的**主干带分组
    //     ② 段内按锚点排序 → 整簇**以簇心为基准**排开
    //     ③ 溢出由**防重叠 pass**兜底
    const segmentGroups = new Map<string, { layer: string; items: MountItem[] }>();
    const looseItems: MountItem[] = [];

    for (const it of items) {
      const seg = segmentOf(it.anchor);
      if (!seg) {
        looseItems.push(it);
        continue;
      }
      const key = `${seg.layer}@${Math.round(seg.lo)}`;
      const entry = segmentGroups.get(key) ?? { layer: seg.layer, items: [] };
      entry.items.push(it);
      segmentGroups.set(key, entry);
    }

    // ══════════════════════════════════════════════════════════
    // ★★★★ v35：**跨带网格** —— 三段共享的列位
    // ══════════════════════════════════════════════════════════
    //
    //   ★ 关键设计：
    //     每个「段」有自己的**首选列区间**（本段的推进方向范围）。
    //     但实际分配时，**优先填自己段的列**，
    //     填满了就**借用邻段的空列**（全局列池），
    //     这样数量多时能横向铺开，而不是竖着叠成一根柱 ✅
    //
    //   ★ 列池由 `buildColumnPool` 构建，**同一个口袋的所有调用共享** ——
    //     数据体 + 跟着数据体的支撑层都在上方 → 不能各自选列 ✅
    const crossGap = MOUNT_ROW_GAP;
    const { columns, used: usedColumns, rows: rowOfColumn } = pool;

    /**
     * ★ 段内排布 —— **跨带网格**：一格一格铺开。
     *
     * @param group  这一段的框
     */
    const placeInSegment = (
      group: MountItem[],
      seg: { lo: number; hi: number },
      layer: string,
    ): void => {
      // ★ 区自己的**横截面**范围 —— 挂载贴着**自己这一段**排
      const ze = zoneExtent.get(layer);
      // ★ 兜底：没有该段信息时用全局范围
      const zoneLo = ze?.lo ?? trunkTop;
      const zoneHi = ze?.hi ?? trunkBottom;

      // ★ 按锚点排序（锚点 = 挂载的「语义位置」，决定先放哪个）
      const sorted = [...group].sort((a, b) => a.anchor - b.anchor);

      // ══════════════════════════════════════════════════════════
      // ★ 分配：每个框 → (列, 排)
      // ══════════════════════════════════════════════════════════
      //
      //   ★ 策略（v35）：
      //     · **首选离锚点最近的空列** ——
      //       锚点 = 挂载的「语义位置」
      //       （数据体 = 上游→下游的中点；支撑层 = 宿主所在位置）
      //       ⇒ 选最近的列 → 位置语义**完整保留** ✅
      //     · 同段内已占用的列 → 顺延到该段的下一个空列
      //     · 全局列池用尽 → 复用**最靠近锚点**的列，往下加排
      //     · 同一列上，第 n 个框 → 第 n 排（cross 方向）
      //
      //   ★ 为什么「按锚点选列」而不是「按段选列」：
      //     一个数据体从「功能」流到「基础」，
      //     它的锚点在**两段之间** ——
      //     若强行钉到「基础段」的列，就丢掉了「它在中间」这个信息 ❌
      //     按锚点选最近的列 → 它就落在两段之间的**空隙列**上 ✅
      for (const it of sorted) {
        // ── 选列 ──
        //
        //   ★★★ v35：**按锚点选最近的空列**，但**不许越过宿主那一侧** ★★★
        //
        //   ★ 「不许越过」的准确含义：
        //     挂载只允许落在**自己这一段**以及**紧邻的空隙列**里 ——
        //     也就是「宿主所在段的区间」向两侧各扩一列。
        //     ⇒ 「功能段的支撑层」绝不会跑到「入口段的列」上去 ❌
        //     ⇒ 但「功能 → 基础」中点的数据体，
        //     其锚点落在**两段之间的空隙** → 允许落在那个空隙列 ✅
        //
        //   ★ 为什么用「区间 + 扩展」而不是「距离比较」：
        //     距离比较会出现「两边差不多近 → 随机落到更远的那侧」，
        //     而**区间**能确定性地表达「属于哪一段」 ✅
        const laneLo = seg.lo - pool.alongSize - MOUNT_GRID_GAP;
        const laneHi = seg.hi + pool.alongSize + MOUNT_GRID_GAP;

        let col: number | undefined;
        let bestDist = Infinity;
        // ① 区间内的空列 → 取离锚点最近的
        for (const c of columns) {
          if (usedColumns.has(c)) continue;
          if (c < laneLo - 1 || c > laneHi + 1) continue;
          const d = Math.abs(c - it.anchor);
          if (d < bestDist) {
            bestDist = d;
            col = c;
          }
        }
        // ② 区间内满了 → 全局最近的空列（跨段借位）
        if (col === undefined) {
          bestDist = Infinity;
          for (const c of columns) {
            if (usedColumns.has(c)) continue;
            const d = Math.abs(c - it.anchor);
            if (d < bestDist) {
              bestDist = d;
              col = c;
            }
          }
        }
        // ★ 全局列池都占满了 → 复用**离锚点最近**的列，往下加排
        if (col === undefined) {
          let nearest = Infinity;
          for (const c of columns) {
            const d = Math.abs(c - it.anchor);
            if (d < nearest) {
              nearest = d;
              col = c;
            }
          }
          col ??= (seg.lo + seg.hi) / 2;
        }

        usedColumns.add(col);
        const row = rowOfColumn.get(col) ?? 0;
        rowOfColumn.set(col, row + 1);

        // ── 落位 ──
        // ★ 推进方向：**列心**，但**保留锚点在列内的偏移** ★
        //
        //   ★ 为什么：
        //     一个数据体从「功能」流到「基础」，锚点落在两段**之间**。
        //     若硬钉在列心 → 它的位置会偏离「真正的中点」，
        //     甚至可能跑到离宿主更远的那一侧 ❌
        //     保留列内偏移 → 位置语义完整保留 ✅
        //
        //   ★ 但要**夹在列内**（不能让框越出自己那一列，
        //     否则会和相邻列的框重叠）❌
        const colHalf = pool.alongSize / 2;
        const alongPos = Math.max(
          col - colHalf,
          Math.min(it.anchor, col + colHalf),
        );

        // ★ 横截面：第 row 排 → 沿 cross 往外叠
        //
        //   ★ 排间距用**该口袋的最大框尺寸**做步进 → 绝不重叠 ✅
        //     横向模式：横截面 = y，步进 = 最高框高 + 间距
        //     纵向模式：横截面 = x，步进 = 框宽 + 间距
        const crossStride = pool.crossSize + crossGap;
        const cross = row * crossStride;

        setMountPosInZone(it.unitId, alongPos, cross, side, zoneLo, zoneHi);
      }
    };

    /**
     * ★ 落位 —— 把一个挂载框写到 `positions`（**贴着某一段**）。
     *
     * @param along  推进方向的**中心**（不是左边）
     * @param cross  离挂载行的距离（**正数**，往外叠用）
     * @param zoneLo 段的横截面**起点**（上边 / 左边）
     * @param zoneHi 段的横截面**终点**（下边 / 右边）
     */
    const setMountPosInZone = (
      unitId: string,
      along: number,
      cross: number,
      side: '-' | '+',
      zoneLo: number,
      zoneHi: number,
    ): void => {
      const meta = metaById.get(unitId);
      // ★ 横截面尺寸 —— 决定挂载行离主干多远
      const crossSize = meta
        ? direction === 'horizontal'
          ? mountHeightOf(meta)
          : MOUNT_W
        : MOUNT_H;

      if ((direction as CanvasDirection) === 'horizontal') {
        // ★ side '-' = 数据体行在段的**上方**（y 更小）
        const y =
          side === '-'
            ? zoneLo - MOUNT_ROW_OFFSET - crossSize - cross
            : zoneHi + MOUNT_ROW_OFFSET + cross;
        // ★ along 是**中心**，宽度固定 `MOUNT_W`
        positions.set(unitId, { x: along - MOUNT_W / 2, y });
      } else {
        // ★ side '-' = 数据体行在段的**左侧**（x 更小）
        const x =
          side === '-'
            ? zoneLo - MOUNT_ROW_OFFSET - MOUNT_W - cross
            : zoneHi + MOUNT_ROW_OFFSET + cross;
        // ★ 纵向模式：推进方向是 y，高度可变（数据体可达 154px）
        const h = meta ? mountHeightOf(meta) : MOUNT_H;
        positions.set(unitId, { x, y: along - h / 2 });
      }
    };

    /**
     * ★ 落位 —— 把一个挂载框写到 `positions`。
     *
     * @param along  推进方向的**中心**（不是左边）
     * @param cross  离挂载行的距离（**正数**，往外叠用）
     */
    const setMountPos = (
      unitId: string,
      along: number,
      cross: number,
      side: '-' | '+',
      base: number,
    ): void => {
      const meta = metaById.get(unitId);
      // ★ 横截面尺寸 —— 决定挂载行离主干多远
      const crossSize = meta
        ? direction === 'horizontal'
          ? mountHeightOf(meta)
          : MOUNT_W
        : MOUNT_H;

      if ((direction as CanvasDirection) === 'horizontal') {
        // ★ side '-' = 数据体行在主干**上方**（y 更小）
        const y =
          side === '-'
            ? base - MOUNT_ROW_OFFSET - crossSize - cross
            : base + MOUNT_ROW_OFFSET + cross;
        // ★ along 是**中心**，宽度固定 `MOUNT_W`
        positions.set(unitId, { x: along - MOUNT_W / 2, y });
      } else {
        // ★ side '-' = 数据体行在主干**左侧**（x 更小）
        const x =
          side === '-'
            ? base - MOUNT_ROW_OFFSET - MOUNT_W - cross
            : base + MOUNT_ROW_OFFSET + cross;
        // ★ 纵向模式：推进方向是 y，高度可变（数据体可达 154px）
        const h = meta ? mountHeightOf(meta) : MOUNT_H;
        positions.set(unitId, { x, y: along - h / 2 });
      }
    };

    // ── 逐段排布 ──
    for (const [, entry] of segmentGroups) {
      const seg = segmentOf(entry.items[0]!.anchor)!;
      placeInSegment(entry.items, seg, entry.layer);
    }

    // ── 找不到段的（游离挂载）→ 排在最后一段之后 ──
    if (looseItems.length) {
      // ★ 推进方向的**末尾** ——
      //   横向模式是 x 的最大值，纵向模式是 y 的最大值。
      const lastSeg =
        bandRange.get('foundation') ?? bandRange.get('function') ?? bandRange.get('entry');
      const endOfTrunk =
        direction === 'horizontal'
          ? (lastSeg?.hi ?? trunkBottom)
          : (lastSeg?.hi ?? trunkBottom);
      let cursor = endOfTrunk + SEGMENT_GAP;
      for (const it of looseItems) {
        const meta = metaById.get(it.unitId);
        const sz =
          direction === 'horizontal'
            ? MOUNT_W
            : meta
              ? mountHeightOf(meta)
              : MOUNT_H;
        setMountPos(it.unitId, cursor + sz / 2, 0, side, base);
        cursor += sz + MOUNT_ROW_GAP;
      }
    }
  };

  // ══════════════════════════════════════════════════════════
  // ★★★★ v35：**口袋与列池的分配**
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 三个调用分属**两个口袋**：
  //     · 上/左口袋（side '-'）= 数据体 + 跟着数据体的支撑层
  //     · 下/右口袋（side '+'）= 其余支撑层
  //
  //   ★ **同一个口袋的调用必须共享列池** ——
  //     否则数据体和支持层会选到**同一个列** → 框重叠 ❌
  //
  //   ★ 跨口袋不共享 —— 它们在主干的**两侧**，物理上不冲突 ✅
  const upperItems = [...dataItems, ...supportBesideItems];
  const lowerItems = [...lowerDataItems, ...supportBelowItems];
  const upperPool = buildColumnPool(upperItems);
  const lowerPool = buildColumnPool(lowerItems);

  // 同侧节点一起分配槽位，避免先排完所有数据体再把转换器挤到最外排。
  placeMounts(upperItems, '-', trunkTop, upperPool);
  placeMounts(lowerItems, '+', trunkBottom + MOUNT_ROW_OFFSET, lowerPool);

  // ══════════════════════════════════════════════════════════
  // ★★★ v28：没有挂载点的「孤儿」挂载节点
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 数据体 / 支撑层里，有一部分**不属于任何挂载点**
  //     （比如它只是「被引用」，但没有构成流动或挂载关系）。
  //   ★ 还有一部分是**链路上的参与者**（比如 `PoolConverter#toVO`
  //     —— 它被 `PoolService` 调用，但内核没有为它生成挂载记录）。
  //
  //   ★ v28 的处理：按**边**找它在主干上的位置 ——
  //     「谁调用了它」/「它调用了谁」，
  //     那一端通常在主干带里。
  //     找到就挂在那一段（横切在上/下方），
  //     找不到才排到末尾兜底。
  const orphans = mountNodes.filter((n) => !positions.has(n.id));
  if (orphans.length) {
    // ── 先按边找锚点 ──
    const anchored: MountItem[] = [];
    const unanchored: string[] = [];
    for (const n of orphans) {
      let anchor: number | undefined;
      for (const e of edges) {
        const other = e.from === n.id ? e.to : e.to === n.id ? e.from : undefined;
        if (!other) continue;
        const otherMeta = metaById.get(other);
        const otherPos = positions.get(other);
        if (otherMeta && otherPos && !isMountLayer(otherMeta.layer)) {
          anchor = anchorOf(other);
          break;
        }
      }
      if (anchor === undefined) unanchored.push(n.id);
      else anchored.push({ unitId: n.id, anchor });
    }

    // ── 有锚点的 → 挂到对应那一段（横向模式下「上方」是数据体，撑住层次）──
    //
    //   ★ 支撑层 / 未分类统一排在**下方** ——
    //     它们不是「层间流动的载体」，不该占用上方那条数据体行。
    //
    //   ★ v35：与「其余支撑层」**共享下口袋的列池** → 不会撞列 ✅
    placeMounts(anchored, '+', trunkBottom + MOUNT_ROW_OFFSET, lowerPool);

    // ── 真孤儿 → 排在末尾兜底 ──
    if (unanchored.length) {
      const tailOffset = offset;
      const orphanBase = trunkBottom + MOUNT_ROW_OFFSET * 2;
      // ★★★ v29：兜底行也要**保证不重叠** ★★★
      //
      //   旧实现按固定的 `MOUNT_H`（34px）步进 ——
      //   但数据体框会**撑高**（有字段时可达 154px），
      //   于是相邻的两个孤儿框**压在一起** ❌
      //
      //   现在按每个框的**实际高度**累加。
      let cursor = tailOffset;
      unanchored.forEach((id) => {
        const meta = metaById.get(id);
        if ((direction as CanvasDirection) === 'horizontal') {
          positions.set(id, { x: cursor, y: orphanBase });
          cursor += MOUNT_W + MOUNT_ROW_GAP;
        } else {
          // ★ 纵向模式：推进方向是 y ——
          //   步进必须按**实际高度**算（数据体框可达 154px），
          //   否则相邻的孤儿框会压在一起 ❌
          const h = meta ? mountHeightOf(meta) : MOUNT_H;
          positions.set(id, { x: orphanBase, y: cursor });
          cursor += h + MOUNT_ROW_GAP;
        }
      });
    }
  }

  // ══════════════════════════════════════════════════════════
  // ★★★ v29：**最终防重叠** —— 「任何情况下都不会互相遮挡」
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 用户原话：
  //     「当前还是会有存在不同node间重复遮挡的问题，
  //       首先保障任何情况下都不会互相遮挡」
  //
  //   ★ 设计原则（v29 修正）：
  //     **只挪真正重叠的，不挪不重叠的**。
  //     之前的版本把所有节点都重算了一遍 ——
  //     于是「挂载对齐锚点」的语义被破坏了
  //     （挂载框不再正对它的宿主节点）。
  //
  //   ★ 做法：
  //     ① 只处理**挂载节点** —— 主干节点的位置是布局的**核心语义**
  //        （等距三层、层内竖排），绝不能动。
  //     ② 两两检查**真实重叠**（两个矩形有交集）。
  //     ③ 重叠了 → 沿推进方向推开（推到对方的外侧），
  //        推不开就沿横截方向让开（换一行）。
  //     ④ **不重叠 → 一点不动** ✅
  {
    /**
     * ★ 节点在两个轴上的尺寸。
     *
     * ★ `alongSize` = 推进方向的长度（x / y）
     * ★ `crossSize` = 横截方向的长度（y / x）
     */
    const sizeOf = (id: string): { alongSize: number; crossSize: number } => {
      const meta = metaById.get(id);
      if (!meta) return { alongSize: NODE_W, crossSize: NODE_H };
      if (isMountLayer(meta.layer)) {
        // ★ 挂载：推进方向长度 = 宽度（横向）/ 高度（纵向）
        //   横截方向长度 = 高度（横向）/ 宽度（纵向）
        return direction === 'horizontal'
          ? { alongSize: MOUNT_W, crossSize: mountHeightOf(meta) }
          : { alongSize: mountHeightOf(meta), crossSize: MOUNT_W };
      }
      // ★ 主干：推进方向 = NODE_W / NODE_H，横截方向反之
      return direction === 'horizontal'
        ? { alongSize: NODE_W, crossSize: heightOf(meta) }
        : { alongSize: heightOf(meta), crossSize: NODE_W };
    };

    /** ★ 挂载节点（可动）+ 主干节点（不可动，但参与冲突判定）。 */
    interface Box {
      id: string;
      /** 推进方向的**中心** */
      along: number;
      /** 横截方向的**起点** */
      cross: number;
      /** 推进方向的长度 */
      w: number;
      /** 横截方向的长度 */
      h: number;
      movable: boolean;
    }

    const boxes: Box[] = [];
    for (const [id, pos] of positions) {
      const meta = metaById.get(id);
      if (!meta) continue;
      const { alongSize, crossSize } = sizeOf(id);
      const isMount = isMountLayer(meta.layer);
      boxes.push({
        id,
        along: direction === 'horizontal' ? pos.x + alongSize / 2 : pos.y + alongSize / 2,
        cross: direction === 'horizontal' ? pos.y : pos.x,
        w: alongSize,
        h: crossSize,
        movable: isMount,
      });
    }

    /** ★ 真实重叠判定 —— 两个矩形有交集。 */
    const overlaps = (a: Box, b: Box): boolean =>
      Math.abs(a.along - b.along) < (a.w + b.w) / 2 &&
      a.cross < b.cross + b.h &&
      b.cross < a.cross + a.h;

    /** ★ 挂载节点按「沿推进方向」排序 —— 从左到右依次处理。 */
    const movableBoxes = boxes
      .filter((b) => b.movable)
      .sort((a, b) => a.along - b.along);

    /** ★ 已定稿的框（含所有主干节点）。 */
    const settled: Box[] = boxes.filter((b) => !b.movable);

    /**
     * ★★★ v29：**槽位搜索** —— 保证**任何情况下都不重叠** ★★★
     *
     * ══════════════════════════════════════════════════════════════
     * ★ 算法
     * ══════════════════════════════════════════════════════════════
     *
     *   对每个挂载框：
     *     ① 沿着**横截轴**从「贴近主干」的位置开始，
     *        一步步往外扫（步进 = 自身高度 + 间距）；
     *     ② 找到第一个**不与任何已定稿框重叠**的位置 → 落位 ✅
     *     ③ 扫完一圈还找不到 → 沿**推进轴**让开一点再试
     *
     * ══════════════════════════════════════════════════════════════
     * ★ 为什么这样一定能收敛
     * ══════════════════════════════════════════════════════════════
     *
     *   横截轴是**无界**的 —— 只要一直往外扫，
     *   总会找到一块空地（前面定稿的框是有限的）。
     *   所以**必然**能找到不重叠的位置 ✅
     *
     * ══════════════════════════════════════════════════════════════
     * ★ 为什么沿横截轴扫，而不是沿推进轴
     * ══════════════════════════════════════════════════════════════
     *
     *   六区布局里，**横截轴**才是「往外叠」的方向 ——
     *   同一区的框本来就该在横截方向上排开。
     *   沿推进轴推会破坏「归到哪一区」的语义 ❌
     *
     * ★ 但**跨区**冲突（不同区的框撞上了）怎么办？
     *   它们的横截区间**不相交**（一上一下 / 一左一右），
     *   所以横截扫描时不会撞到它们 ——
     *   只有推进区间相交才会撞上，那就沿推进轴让开。
     */
    /**
     * ★★★★ v35：**网格行高** —— 防重叠 pass 的横截面步进。
     *
     * ★ 为什么要统一：
     *   网格布局已经把绝大多数框排整齐了，
     *   这个 pass 只是**兜底**（万一有漏网之鱼）。
     *   兜底时必须**按整行跳**，否则会把排的整齐感打破 ❌
     *
     * ★ 横向模式：横截面 = y → 步进 = 最高框高 + 行间距
     * ★ 纵向模式：横截面 = x → 步进 = 框宽 + 行间距
     */
    const gridStride = (() => {
      if (direction !== 'horizontal') return MOUNT_W + MOUNT_ROW_GAP;
      let mx = MOUNT_H;
      for (const b of movableBoxes) mx = Math.max(mx, b.h);
      return mx + MOUNT_ROW_GAP;
    })();

    for (const b of movableBoxes) {
      let along = b.along;
      let cross = b.cross;

      // ★ 沿横截轴**逐步往外扫** ——
      //   起点就是当前 cross（贴着主干的理想位置）。
      let found = false;
      for (let step = 0; step < 200; step++) {
        const candidate: Box = { ...b, along, cross };
        const hit = settled.find((s) => overlaps(candidate, s));
        if (!hit) {
          found = true;
          break;
        }
        // ★ 撞上了 → **跳一整行**（v35：网格步进，不是自身高度）★★
        //   ★ 为什么要按整行跳：
        //     v29 按「自身高度 + 间距」挪 → 落点是**任意偏移**，
        //     排与排之间**错位** → 网格的整齐感被破坏 ❌
        //     按整行跳 → 落点永远是**网格行** → 排严格对齐 ✅
        //
        //   ★ 方向：**远离主干** ——
        //   数据体行在主干上方/左侧 → 往上/往左挪；
        //   支撑层行在主干下方/右侧 → 往下/往右挪。
        const outward = b.cross <= trunkCrossCenter ? -gridStride : gridStride;
        cross += outward;
      }

      // ★ 横截轴扫完还撞 → 沿**推进轴**让开一点，再扫一轮
      if (!found) {
        for (const s of settled) {
          if (!overlaps({ ...b, along, cross }, s)) continue;
          const pushRight = s.along + s.w / 2 + MIN_NODE_GAP + b.w / 2;
          const pushLeft = s.along - s.w / 2 - MIN_NODE_GAP - b.w / 2;
          along = pushRight - b.along <= b.along - pushLeft ? pushRight : pushLeft;
        }
        // ★ 再扫一轮横截轴（此时推进方向已经让开了）
        for (let step = 0; step < 200; step++) {
          const candidate: Box = { ...b, along, cross };
          if (!settled.some((s) => overlaps(candidate, s))) {
            found = true;
            break;
          }
          const outward = b.cross <= trunkCrossCenter ? -gridStride : gridStride;
          cross += outward;
        }
      }

      // ★ 写回（along 是**中心**，cross 是**起点**）
      if ((direction as CanvasDirection) === 'horizontal') {
        positions.set(b.id, { x: along - b.w / 2, y: cross });
      } else {
        positions.set(b.id, { x: cross, y: along - b.w / 2 });
      }

      // ★ 定稿 —— 后续的挂载要避开它
      settled.push({ ...b, along, cross });
    }
  }
  } // ── end of vertical mode ──

  // ══════════════════════════════════════════════════════════
  // ── 组装节点 ──
  // ══════════════════════════════════════════════════════════
  const out: CanvasNode[] = [];
  for (const n of nodes) {
    const pos = positions.get(n.id);
    if (!pos) continue;
    const isMount = isMountLayer(n.layer);
    out.push({
      id: n.id,
      label: n.label,
      layer: n.layer,
      kind: n.kind,
      unitKind: n.unitKind,
      focus: n.focus,
      sub: n.sub,
      methods: n.methods,
      helperMethods: n.helperMethods,
      // ★★★ v21：字段 —— 数据体框里显示的字段
      fields: n.fields,
      // ★★★ v30：类内关联 —— 类框底部那几行
      selfRefs: n.selfRefs,
      x: pos.x,
      y: pos.y,
      w: isMount ? MOUNT_W : NODE_W,
      // ★★★ v12：挂载节点（数据体 / 支撑层）**有方法时也要撑高** ——
      //   原来一律用 MOUNT_H（34px），
      //   于是 `AgentModelRuntime` 这种带方法的框被压扁，
      //   方法行挤不出来 / 溢出裁掉。
      h: isMount ? mountHeightOf(n) : heightOf(n),
    });
  }

  // ══════════════════════════════════════════════════════════
  // ── 组装边（同一节点 ↔ 同一数据体 / 支撑节点收敛为单边）──
  // ══════════════════════════════════════════════════════════
  const unorderedPairKey = (u: string, v: string): string =>
    u < v ? `${u}<->${v}` : `${v}<->${u}`;
  const layerOf = (id: string): string | undefined => metaById.get(id)?.layer;
  const isData = (id: string): boolean => layerOf(id) === 'data';
  const isSupport = (id: string): boolean => layerOf(id) === 'support';

  const appendEdgeMethodLabel = (
    target: CanvasEdge,
    nextLabel: string | undefined,
    nextMethod?: CanvasEdge['method'],
  ): void => {
    const existing = target.labels ?? (target.label ? [target.label] : []);
    const nextList = [...existing];
    if (nextLabel && !nextList.includes(nextLabel)) {
      nextList.push(nextLabel);
    }
    if (nextList.length > 0) target.labels = nextList;
    if (!target.label && nextLabel) target.label = nextLabel;
    if (!target.method && nextMethod) target.method = nextMethod;
  };

  const outEdges: CanvasEdge[] = [];
  const seen = new Set<string>();
  const dataPairEdges = new Map<string, CanvasEdge>();
  const supportPairEdges = new Map<string, CanvasEdge>();

  for (const e of edges) {
    if (!positions.has(e.from) || !positions.has(e.to)) continue;
    const touchesData = isData(e.from) !== isData(e.to);
    const touchesSupport = isSupport(e.from) !== isSupport(e.to);
    const pk = unorderedPairKey(e.from, e.to);

    if (touchesData) {
      const existing = dataPairEdges.get(pk);
      if (existing) {
        appendEdgeMethodLabel(existing, e.label ?? e.method?.to, e.method);
        continue;
      }
      const copy: CanvasEdge = {
        ...e,
        ...(e.label ? { labels: [e.label] } : {}),
      };
      outEdges.push(copy);
      dataPairEdges.set(pk, copy);
      continue;
    }

    if (touchesSupport && supportPairEdges.has(pk) && e.kind === 'code') {
      appendEdgeMethodLabel(supportPairEdges.get(pk)!, e.label ?? e.method?.to, e.method);
      continue;
    }

    const key = `${e.from}->${e.to}#${e.kind}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const copy: CanvasEdge = {
      ...e,
      ...(e.label ? { labels: [e.label] } : {}),
    };
    outEdges.push(copy);
    if (touchesSupport && !supportPairEdges.has(pk)) {
      supportPairEdges.set(pk, copy);
    }
  }

  const upsertDataMountEdge = (
    trunkId: string,
    dataId: string,
    preferredFrom: string,
    preferredTo: string,
    methodLabel: string | undefined,
    methodObj: CanvasEdge['method'],
    via: string | undefined,
  ): void => {
    const pk = unorderedPairKey(trunkId, dataId);
    const existing = dataPairEdges.get(pk);
    if (existing) {
      appendEdgeMethodLabel(existing, methodLabel, methodObj);
      // ★ 若此前是普通静态 code 边，原地升级为语义更准确的 data 边并保留原有标签
      if (existing.kind === 'code') {
        existing.kind = 'data';
        existing.from = preferredFrom;
        existing.to = preferredTo;
        if (methodObj) existing.method = methodObj;
        if (methodLabel) existing.label = methodLabel;
      } else if (existing.kind === 'data' && existing.from === dataId && preferredFrom === trunkId) {
        // ★ 同一节点既有入参又有返回指向同一数据体时，方向统一规范为主动依赖方 → 数据体
        existing.from = trunkId;
        existing.to = dataId;
        if (methodObj) existing.method = methodObj;
        if (methodLabel) existing.label = methodLabel;
      }
      return;
    }
    const edge: CanvasEdge = {
      from: preferredFrom,
      to: preferredTo,
      kind: 'data',
      via,
      method: methodObj,
      label: methodLabel,
      ...(methodLabel ? { labels: [methodLabel] } : {}),
    };
    outEdges.push(edge);
    dataPairEdges.set(pk, edge);
  };

  for (const m of mounts) {
    const unitId = mountNodeIdOf(m.unitId);
    const fromId = m.from ? mountNodeIdOf(m.from) : undefined;
    const toId = m.to ? mountNodeIdOf(m.to) : undefined;
    const hostId = m.host ? mountNodeIdOf(m.host) : undefined;

    if (m.domain === 'data' && (fromId || toId || hostId)) {
      if (!positions.has(unitId)) continue;

      if (fromId && positions.has(fromId)) {
        upsertDataMountEdge(
          fromId,
          unitId,
          fromId,
          unitId,
          m.fromMethod,
          m.fromMethod ? { from: m.fromMethod, to: unitId } : undefined,
          m.via,
        );
      }

      if (toId && positions.has(toId)) {
        upsertDataMountEdge(
          toId,
          unitId,
          unitId,
          toId,
          m.toMethod,
          m.toMethod ? { from: unitId, to: m.toMethod } : undefined,
          m.via,
        );
      }

      if (!fromId && !toId && hostId && positions.has(hostId)) {
        upsertDataMountEdge(hostId, unitId, hostId, unitId, m.hostMethod, undefined, m.via);
      }
    } else if (m.domain === 'support' && hostId) {
      if (!positions.has(hostId) || !positions.has(unitId)) continue;
      const pk = unorderedPairKey(hostId, unitId);
      const existing = supportPairEdges.get(pk);
      if (existing) {
        appendEdgeMethodLabel(existing, m.hostMethod);
        if (existing.kind === 'code') {
          existing.kind = 'mount';
          existing.from = hostId;
          existing.to = unitId;
        }
        continue;
      }
      const edge: CanvasEdge = {
        from: hostId,
        to: unitId,
        kind: 'mount',
        via: m.via,
        label: m.hostMethod,
        ...(m.hostMethod ? { labels: [m.hostMethod] } : {}),
      };
      outEdges.push(edge);
      supportPairEdges.set(pk, edge);
    }
  }

  return { nodes: out, edges: outEdges, lanes };
}

