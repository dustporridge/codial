/** 画布链路显示模式：精简链路 / 标准链路 / 完整链路（compact 为 standard 的兼容别名）。 */
export type CanvasNodeMode = 'minimal' | 'standard' | 'full' | 'compact';

export function resolveEffectiveNodeMode(
  nodeMode: CanvasNodeMode | undefined,
  nodeId: string,
  toggledNodeIds?: ReadonlySet<string>,
): 'minimal' | 'standard' | 'full' {
  const base = nodeMode === 'compact' ? 'standard' : (nodeMode ?? 'standard');
  const toggled = toggledNodeIds?.has(nodeId) ?? false;
  if (base === 'minimal') return toggled ? 'full' : 'minimal';
  if (base === 'full') return toggled ? 'standard' : 'full';
  return toggled ? 'full' : 'standard';
}

/** 画布上的一个节点。 */
export interface CanvasNode {
  id: string;
  label: string;
  /** 所属层 —— 决定颜色 */
  layer: string;
  /** 节点种类 */
  kind: 'entry' | 'unit' | 'table' | 'method';
  /** 单元细粒度类型（如 route-view / store / component / composable / layout / router / guard / api） */
  unitKind?: string;
  /** 是否是当前焦点 */
  focus?: boolean;
  /** 副标题 */
  sub?: string;
  /**
   * ★★★ 方法维度 —— 「文件框里列方法」。
   *
   *   ★ active  = 链路上那个方法（高亮）
   *   ★ siblings = 同文件的其它方法（灰显占位）
   *
   *   ★ 这就是 UML 类图的说法：
   *     文件 = 类框，方法 = 类框里的槽位。
   */
  methods?: CanvasMethod[];
  /** 折叠待按需展开的辅助方法（点击右上角展开后在独立辅助容器内展示） */
  helperMethods?: CanvasMethod[];
  /**
   * ★★★ v21：**字段列表** —— 数据体框里显示的字段。
   *
   *   ★ 数据体是**纯被动的** —— 它没有行为，只有形状。
   *     所以选它的时候，画布上那个框显示的是**字段**
   *     （`conversationId: String` / `message: String ✓`），
   *     而不是「谁用了它」那一大堆别的层。
   */
  fields?: CanvasField[];
  /**
   * ★★★ v30：**类内关联** —— 「这个类内部的方法互相调用」。
   *
   *   ★ 用户原话：
   *     「一个类多个方法关联时，使用类内关联的形式显示」
   *
   *   ★ 为什么需要它：
   *     合并成类框后，`PoolService#list → PoolService#memberCounts`
   *     这条边聚合后变成「PoolService 连 PoolService」——
     *     **自己连自己**，视觉上等于消失 ❌
     *     所以内核把这类自引用单独记在这里。
   *
   * ★★★ v31：**结构化** —— 前端在类框**内部**画箭头：
   *   一条主线从「list」行引出，
   *   每到一个目标方法行就折返指向它。
   *
   *   ★ 语义：这是「类内部的协作」，不是「跨类的链路」。
   */
  selfRefs?: CanvasSelfRef[];
  /** ★ 落点坐标（由布局算法算出） */
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * ★★★ v31：**类内关联**（结构化） —— 「谁调了谁」。
 *
 * ★ 只有方法名 —— 它要跟类框里的**方法行**对得上。
 */
export interface CanvasSelfRef {
  from: string;
  to: string;
}

/** ★★★ v21：画布节点里的一个字段。 */
export interface CanvasField {
  name: string;
  /** 字段类型 */
  type: string;
  /** 是否必填 */
  required?: boolean;
  /** 注释 */
  comment?: string;
}

/** 画布节点里的一个方法。 */
export interface CanvasMethod {
  id: string;
  name: string;
  /** ★ 是否是「选中的那个方法」 */
  active?: boolean;
  /** 签名摘要 */
  signature?: string;
  /**
   * ★★★ v12：参数列表摘要 —— `AgentChatRequest, String`。
   *
   *   ★ 为什么单独抽出来：
   *     签名是 `chat(AgentChatRequest): void` 这种整串，
   *     但画布上 `name` 已经单独渲染了，
   *     再显示整串就重复了 —— 只补上「参数」这一段。
   *
   *   ★ 这一段就是用户要的关键信息：
   *     「入口层的方法 create(DTO) 里的 DTO 到底是哪个类」。
   */
  params?: string;
  /**
   * ★★★ v8：源文件里的位置（0 起）。
   *
   *   ★ 用途：把高亮方法**放回原位** ——
   *     切换同一个 Controller 的不同接口时，
   *     方法列表的顺序保持不变，只有「哪个被点亮」变了。
   *     否则高亮的每次都跳到第一位，用户的眼睛要重新找位置。
   */
  order?: number;
  /**
   * ★★★ v26：**这是辅助方法吗** —— 「它是内部细节，不是对外契约」。
   *
   *   ★ 用户原话：
   *     「工程目录和画布中对应类中的方法**显示效果也不同**」
   *
   *   ★ 画布里用它把辅助方法**淡显**（斜体），
   *     和核心方法在视觉上分开。
   */
  helper?: boolean;
  /**
   * ★★★ v30：**它在这条链路上出现过吗** —— 「类内关联」的次级高亮。
   *
   *   ★ 用户原话：
   *     「一个类多个方法关联时，使用类内关联的形式显示」
   *
   *   ★ 三个层次（UML 类图的「槽位」区分）：
   *     · `active`  = 中心方法      → 实心高亮（当前焦点）
   *     · `onChain` = 链路上出现过的 → 次级高亮（蓝框）
   *     · 无标记    = 同文件其它方法 → 灰显
   *
   *   ★ `onChain` 是**内核合并类框时**打的标记 ——
   *     合并前它是「方法节点」，合并后它是「类框里的一个槽位」。
   */
  onChain?: boolean;
  /**
   * ★★★ v31：**它被框内箭头指向吗** —— 「中心方法直接调了它」。
   *
   *   ★ 这是**另一个维度**，跟 `onChain` 独立：
   *     · `onChain` = 「它在这条链路上出现过」
   *     · `selfRefTarget` = 「中心方法**直接调了**它」
   *
   *   ★ 一个方法可以两者都是（`loadRatioMap` 既是链路上的、
   *     又是被 `list` 直接调的），也可以都不是。
   */
  selfRefTarget?: boolean;
  /** 所属核心方法名（用于辅助方法树形缩进） */
  parentCore?: string;
  /** 是否是该核心方法下最后一个辅助方法 */
  isLastChild?: boolean;
}

/**
 * ★★★ v32：**边的种类** —— UML 六关系 + 两种非类关系。
 *
 * | kind          | UML 关系 | 线型 | 箭头       |
 * |---------------|----------|------|------------|
 * | `extends`     | 继承     | 实线 | 空心三角   |
 * | `implements`  | 实现     | 虚线 | 空心三角   |
 * | `composition` | 组合     | 实线 | 实心菱形   |
 * | `aggregation` | 聚合     | 实线 | 空心菱形   |
 * | `association` | 关联     | 实线 | 普通箭头   |
 * | `code`        | 依赖     | 虚线 | 普通箭头   |
 * | `table`       | （数据流）| 虚线 | 无箭头     |
 * | `http`        | （调用） | 实线 | 普通箭头   |
 * | `data`        | （数据体）| 虚线 | 无箭头     |
 * | `mount`       | （挂载） | 点线 | 无箭头     |
 */
export type CanvasEdgeKind =
  | 'code'
  | 'table'
  | 'http'
  | 'data'
  | 'mount'
  | 'extends'
  | 'implements'
  | 'composition'
  | 'aggregation'
  | 'association';

// ══════════════════════════════════════════════════════════
// ★★★ v32：**UML 箭头符号**
// ══════════════════════════════════════════════════════════

/** ★ 一个 marker 的定义。 */
export interface UmlMarker {
  id: string;
  shape: 'triangle' | 'diamond' | 'arrow';
  /** 填充色 —— 空心符号用 'none' */
  fill: string;
  /** 描边色 */
  stroke: string;
}

/**
 * ★ 各种 UML 关系对应的箭头符号。
 *
 * ★ 照 uml.md 的关系表：
 *   · 继承（泛化）→ **空心三角** + 实线
 *   · 实现         → **空心三角** + 虚线
 *   · 组合         → **实心菱形** + 实线
 *   · 聚合         → **空心菱形** + 实线
 *   · 关联 / 依赖  → **普通箭头**
 */
export const UML_MARKERS: UmlMarker[] = [
  // ★ 空心三角 —— 继承 / 实现
  { id: 'rc-arrow-hollow', shape: 'triangle', fill: 'none', stroke: 'var(--layer-plain, #64748b)' },
  // ★ 实心菱形 —— 组合
  { id: 'rc-arrow-composition', shape: 'diamond', fill: 'var(--layer-plain, #64748b)', stroke: 'var(--layer-plain, #64748b)' },
  // ★ 空心菱形 —— 聚合
  { id: 'rc-arrow-aggregation', shape: 'diamond', fill: 'none', stroke: 'var(--layer-plain, #64748b)' },
  // ★ 普通箭头 —— 关联 / 依赖
  { id: 'rc-arrow-solid', shape: 'arrow', fill: 'var(--layer-plain, #64748b)', stroke: 'var(--layer-plain, #64748b)' },
];

/**
 * ★ 边类型 → marker id。
 *
 * ★ 注意 `table` / `data` / `mount` **没有箭头** ——
 *   它们是「数据流」不是「控制流」，
 *   UML 里数据流用的是**开放箭头**（不是实心三角），
 *   画成实心三角会误导成「调用」。
 */
export const UML_MARKER_OF: Partial<Record<CanvasEdgeKind, string>> = {
  extends: 'rc-arrow-hollow',
  implements: 'rc-arrow-hollow',
  composition: 'rc-arrow-composition',
  aggregation: 'rc-arrow-aggregation',
  association: 'rc-arrow-solid',
  code: 'rc-arrow-solid',
  http: 'rc-arrow-solid',
};

/** 边层色与 SVG 箭头颜色变量映射（直接引用 CSS 变量，日/夜切换零重绘同步） */
export const EDGE_TONE_VAR: Record<EdgeSemantics, string> = {
  entry: 'var(--layer-entry, #2563eb)',
  function: 'var(--layer-function, #e11d48)',
  foundation: 'var(--layer-foundation, #d97706)',
  support: 'var(--layer-support, #7c3aed)',
  data: 'var(--layer-data, #059669)',
  table: 'var(--layer-table, #d97706)',
  ui: 'var(--layer-ui, #ea580c)',
  request: 'var(--layer-request, #7c3aed)',
  uml: 'var(--layer-support, #7c3aed)',
  plain: 'var(--layer-plain, #64748b)',
};

export const TONED_UML_MARKERS: UmlMarker[] = [
  ...UML_MARKERS,
  ...(Object.entries(EDGE_TONE_VAR) as Array<[EdgeSemantics, string]>).flatMap(([tone, color]) =>
    tone === 'plain'
      ? []
      : UML_MARKERS.map((m) => ({
          id: `${m.id}-${tone}`,
          shape: m.shape,
          fill: m.fill === 'none' ? 'none' : color,
          stroke: color,
        })),
  ),
];

export function edgeMarkerId(
  kind: CanvasEdgeKind,
  semantics: EdgeSemantics,
): string | undefined {
  const base = UML_MARKER_OF[kind];
  if (!base) return undefined;
  return semantics === 'plain' ? base : `${base}-${semantics}`;
}

/**
 * 根据当前选中节点与选中连线，计算需要整体高亮的节点 id 集合：
 * - 单击节点：高亮该节点
 * - 单击连线：同时高亮该连线连接的起点与终点两个节点
 */
export function resolveHighlightedNodeIds(
  selectedNodeId: string | null,
  selectedEdge: Pick<CanvasEdge, 'from' | 'to'> | null,
): Set<string> {
  const ids = new Set<string>();
  if (selectedNodeId) ids.add(selectedNodeId);
  if (selectedEdge) {
    ids.add(selectedEdge.from);
    ids.add(selectedEdge.to);
  }
  return ids;
}

/**
 * ★ UML 关系的中文名 —— 图例上显示。
 *
 * ★ 照 uml.md 的关系表。
 */
export const UML_RELATION_LABEL: Partial<Record<CanvasEdgeKind, string>> = {
  extends: '继承',
  implements: '实现',
  composition: '组合',
  aggregation: '聚合',
  association: '关联',
  code: '依赖',
};

/** ★ 图例里小图标的线长。 */
export const UML_LEGEND_LEN = 22;

/**
 * ★ 画布上**实际出现**的 UML 关系类型（按固定顺序）。
 *
 * ★ 只显示真的有的 —— 图例不能是一张「可能有用」的清单。
 */
export function umlKindsOf(edges: CanvasEdge[]): CanvasEdgeKind[] {
  const ORDER: CanvasEdgeKind[] = [
    'extends',
    'implements',
    'composition',
    'aggregation',
    'association',
    'code',
  ];
  const present = new Set(edges.map((e) => e.kind));
  return ORDER.filter((k) => present.has(k));
}

/** 挂载区节点按 unitKind 的聚类排序权重（子组件 → Hook → 布局 → 其它支撑 → 数据体）。 */
export const MOUNT_UNIT_KIND_ORDER: Record<string, number> = {
  presentation: 0,
  'shared-ui': 0,
  component: 0,
  composable: 1,
  layout: 2,
  barrel: 3,
  support: 4,
  dto: 5,
};

const SOURCE_FILE_EXT_RE = /\.(vue|ts|tsx|js|jsx|mjs|cjs|py|java|kt|rs|go|css|scss|less|html|json|yaml|yml|xml|sql)$/i;

/** 将可能包含包路径/文件路径的节点名称精简为短类名（保留前端/脚本文件后缀）。 */
export function shortUnitDisplayName(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return trimmed;
  const withoutArity = trimmed.replace(/@\d+$/, '');
  const hashIdx = withoutArity.indexOf('#');
  if (hashIdx >= 0) {
    const unitPart = shortUnitDisplayName(withoutArity.slice(0, hashIdx));
    const methodPart = withoutArity.slice(hashIdx + 1);
    return methodPart ? `${unitPart}#${methodPart}` : unitPart;
  }
  const seg = withoutArity.split(/[/\\:]/).pop() || withoutArity;
  if (SOURCE_FILE_EXT_RE.test(seg)) return seg;
  return seg.split('.').pop() || seg;
}

/** 提取节点的上一级包名/目录名，仅在同画布出现重名类时用于消歧。 */
function extractParentPackage(node: Pick<CanvasNode, 'id' | 'label' | 'sub'>): string | undefined {
  const fromQualified = (value: string | undefined): string | undefined => {
    if (!value) return undefined;
    const withoutMethod = value.split('#')[0] ?? value;
    const seg = withoutMethod.split(/[/\\:]/).pop() ?? withoutMethod;
    if (!SOURCE_FILE_EXT_RE.test(seg) && seg.includes('.')) {
      const parts = seg.split('.').filter(Boolean);
      if (parts.length >= 2) return parts[parts.length - 2];
    }
    const pathParts = withoutMethod.split(/[/\\]/).filter(Boolean);
    if (pathParts.length >= 2) return pathParts[pathParts.length - 2];
    return undefined;
  };

  return (
    fromQualified(node.label) ??
    fromQualified(node.id.split(':').slice(2).join(':')) ??
    fromQualified(node.sub)
  );
}

/**
 * 为画布节点生成展示名称：
 * - `entry` / `table` 保持原样；
 * - `unit` / `method` 默认只显示短类名；
 * - 若当前画布内存在同名类，则仅对冲突节点附带上一级包名（如 `api.OrderService` / `impl.OrderService`）。
 */
export function resolveCanvasNodeLabels(
  nodes: ReadonlyArray<Pick<CanvasNode, 'id' | 'label' | 'kind' | 'sub'>>,
): Map<string, string> {
  const baseLabels = new Map<string, string>();
  const counts = new Map<string, number>();

  for (const n of nodes) {
    const base = n.kind === 'unit' || n.kind === 'method' ? shortUnitDisplayName(n.label) : n.label;
    baseLabels.set(n.id, base);
    if (n.kind === 'unit' || n.kind === 'method') {
      counts.set(base, (counts.get(base) ?? 0) + 1);
    }
  }

  const resolved = new Map<string, string>();
  for (const n of nodes) {
    const base = baseLabels.get(n.id) ?? n.label;
    if ((n.kind === 'unit' || n.kind === 'method') && (counts.get(base) ?? 0) > 1) {
      const parent = extractParentPackage(n);
      resolved.set(n.id, parent ? `${parent}.${base}` : base);
    } else {
      resolved.set(n.id, base);
    }
  }
  return resolved;
}

/** 画布上的一条边。 */
function methodLabelOf(value: string): string {
  const withoutParams = value.replace(/\([^)]*\)$/, '');
  const methodPart = withoutParams.split('#').pop() ?? withoutParams;
  return `${methodPart.split(':').pop() ?? methodPart}()`;
}

export function edgeDisplayLabel(edge: CanvasEdge): string | undefined {
  if (edge.labels?.length) {
    const uniq = [...new Set(edge.labels.map(methodLabelOf))];
    return uniq.join(' / ');
  }
  if (edge.label) return methodLabelOf(edge.label);
  if (edge.method) return methodLabelOf(edge.method.to);
  return undefined;
}

export interface CanvasEdge {
  from: string;
  to: string;
  kind: CanvasEdgeKind;
  /**
   * ★★★ v9：**方法级**的边 —— 「A.foo() 调了 B.bar()」。
   *
   *   ★ 有这个字段的边才画方法名标签 ——
   *     功能层 → 基础层的连线上标出「调了哪个方法」。
   */
  method?: {
    from: string;
    to: string;
  };
  /**
   * ★★★ v12：边上的方法标签 —— 「哪个方法走的这条线」。
   *
   *   ★ 用于数据体边：
   *     `AgentChatController --chat(AgentChatRequest)--> AgentChatRequest`
   *     用户一眼就知道「这个 DTO 是 chat() 带进来的」。
   */
  label?: string;
  /** 同对节点↔数据体多条挂载合并后的原始方法标签列表 */
  labels?: string[];
  /** 边的依据（如「链路」） */
  via?: string;
}

/**
 * ★★★ 边的颜色语义 —— 以「主动依赖方 / 发起者」所在层为主体。
 *
 * - 数据体 / 表属于被动载体，当 `from` 是被动层且 `to` 是代码单元时，
 *   主动依赖方实际是 `to` 端（如 `DTO -> Service` 仍取 `Service` 的层色）。
 */
export type EdgeSemantics =
  | 'entry'
  | 'function'
  | 'foundation'
  | 'support'
  | 'data'
  | 'table'
  | 'ui'
  | 'request'
  | 'uml'
  | 'plain';

const PASSIVE_EDGE_LAYERS = new Set(['data', 'table']);

/**
 * 算边的颜色语义 —— 优先看主动依赖方所在层；未传 `sourceLayer` 时兼容按 `targetLayer` 回退。
 */
export function edgeSemantics(
  _kind: CanvasEdgeKind,
  targetLayer: string | undefined,
  sourceLayer?: string,
): EdgeSemantics {
  const activeLayer =
    sourceLayer !== undefined
      ? PASSIVE_EDGE_LAYERS.has(sourceLayer) &&
        targetLayer &&
        !PASSIVE_EDGE_LAYERS.has(targetLayer)
        ? targetLayer
        : sourceLayer
      : targetLayer;

  switch (activeLayer) {
    case 'entry':
    case 'function':
    case 'foundation':
    case 'support':
    case 'data':
    case 'table':
    case 'ui':
    case 'request':
      return activeLayer;
    default:
      return 'plain';
  }
}

/** 画布的一条挂载 —— 「数据体 / 工具挂在链路的哪一段」。 */
export interface CanvasMount {
  /** 被挂载的节点 id */
  unitId: string;
  /** 挂载的域 */
  domain: 'data' | 'support';
  /** 支撑层：挂在谁身上 */
  host?: string;
  /** 数据体：从谁流向谁 */
  from?: string;
  /** 数据体：流向谁 */
  to?: string;
  kind?: string;
  via?: string;
  /** ★★★ v12：上游哪个方法用到了这个数据体 */
  fromMethod?: string;
  /** ★★★ v12：下游哪个方法消费了这个数据体 */
  toMethod?: string;
  /** ★★★ v12：宿主里哪个方法用到了这个支撑对象 */
  hostMethod?: string;
}

/** 固定主干泳道槽位（及横向走廊附属槽位）。 */
export interface CanvasLaneSlot {
  contractSplit?: number;
  layer: string;
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  empty: boolean;
  /** 是否为数据体/支撑层/未分类的附属槽位 */
  aux?: boolean;
}

/** 画布的完整数据。 */
export interface CanvasData {
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  lanes?: CanvasLaneSlot[];
}

// ══════════════════════════════════════════════════════════
// 布局
// ══════════════════════════════════════════════════════════

/** 节点尺寸（P18 统一规格：宽度 260~300px、标题 36~40px、方法行高 28px、容器高 200~240px）。 */
export const NODE_W = 276;
export const NODE_H = 44;

export const METHOD_ROW_H = 28;
export const METHOD_CONTAINER_MAX_H = 168;
export const HELPER_CONTAINER_MAX_H = 140;
export const HELPER_SECTION_HEAD_H = 22;

export const FIELD_ROW_H = 22;
export const FIELD_CONTAINER_MAX_H = 180;

/**
 * ★★★ v31：**类内关联（框内箭头）最多画几条**。
 *
 * ★ 类内部调用通常就 1~2 条（`list()` 调 `memberCounts()`），
 *   很少超过 4 条 —— 超了就折叠，避免类框变成一堵墙。
 *
 * ★ 与 `MAX_SIBLING_METHODS` 配合：
 *   目标方法被折叠掉时，箭头指向「还有 N 个方法…」那一行。
 */
export const MAX_SELFREFS = 4;

/**
 * ★★★ v31：**框内箭头的主干 x 偏移** —— 距离类框左边缘多少像素。
 *
 * ★ 主干走**左侧**（框内左边框内侧）——
 *   这样箭头从左边指入方法名，**不会挤掉方法签名**。
 */
export const SELFREF_TRUNK_X = 12;

/**
 * ★★★ v31：**框内箭头指入方法名的水平距离** —— 从主干到箭头尖。
 *
 * ★ 够短才不会横穿方法名，太长会盖住后面的文字。
 */
export const SELFREF_ARROW_LEN = 7;

export interface PartitionedNodeMethods {
  allFunctional: CanvasMethod[];
  allHelpers: CanvasMethod[];
  shownFunctional: CanvasMethod[];
  shownHelpers: CanvasMethod[];
  hiddenCount: number;
  canExpand: boolean;
}

/**
 * 将节点的方法统一拆分为「功能方法容器」与「辅助方法容器」：
 * - 收起态（标准链路）：功能容器仅展示当前链路用到的方法（active/onChain），辅助容器收起；
 * - 展开态（单节点展开或全局全部展开）：功能容器展示全部功能方法，辅助容器展示全部辅助方法。
 */
export function partitionNodeMethods(
  node: Pick<CanvasNode, 'methods' | 'helperMethods'>,
  isExpanded: boolean,
): PartitionedNodeMethods {
  const seen = new Set<string>();
  const allFunctional: CanvasMethod[] = [];
  const allHelpers: CanvasMethod[] = [];

  for (const m of [...(node.methods ?? []), ...(node.helperMethods ?? [])]) {
    if (seen.has(m.id)) continue;
    seen.add(m.id);
    if (m.helper) {
      allHelpers.push(m);
    } else {
      allFunctional.push(m);
    }
  }

  const compactFunctional = allFunctional.filter((m) => m.active || m.onChain);
  const compactActiveHelpers = allHelpers.filter((m) => m.active || m.onChain);
  const shownFunctional = isExpanded
    ? allFunctional
    : [...compactFunctional, ...compactActiveHelpers];
  const shownHelpers = isExpanded ? allHelpers : [];
  const hiddenCount = Math.max(
    0,
    allFunctional.length + allHelpers.length - (compactFunctional.length + compactActiveHelpers.length),
  );
  const canExpand = hiddenCount > 0 || allHelpers.length > 0;

  return {
    allFunctional,
    allHelpers,
    shownFunctional,
    shownHelpers,
    hiddenCount,
    canExpand,
  };
}


/**
 * ══════════════════════════════════════════════════════════
 * ★★★ v31：**框内箭头**的几何计算
 * ══════════════════════════════════════════════════════════
 *
 * ★ 画出来长这样（`list` 调三个私有辅助方法）：
 *
 *     ┌────────────────────────────────┐
 *     │ KlineService                    │
 *     ├────────────────────────────────┤
 *     │ ● list() ┐                      │  ← 从 list 行引出
 *     │          │                      │
 *     │   loadRatioMap() ◄┐             │  ← 折返指入
 *     │          │       │              │
 *     │   applyQfq() ◄────┤             │
 *     │          │       │              │
 *     │   queryStockName() ◄┤           │
 *     └────────────────────────────────┘
 *
 * ★ 走**左侧**的原因：
 *   方法名右边是**签名**（`loadRatioMap(String, AdjMode): Map`）——
 *   箭头从右边来会把签名盖掉。
 *   左边是空白，主干贴左边框走，
 *   每个目标行从左边被箭头**指入**，签名完整保留。
 *
 * ★ 坐标全是**框内局部坐标**（`offsetTop` 相对类框）——
 *   因为 SVG 就画在类框内部。
 */
export function selfRefGeometry(
  ref: CanvasSelfRef,
  rowTops: Record<string, number>,
  nodeId: string,
): { d: string; tipX: number; tipY: number } | undefined {
  const fromTop = rowTops[`${nodeId}::${ref.from}`];
  const toTop = rowTops[`${nodeId}::${ref.to}`];
  // ★ 量不到 = 目标方法被折叠了（不在 DOM 里）→ 这条箭头画不了
  if (fromTop === undefined || toTop === undefined) return undefined;

  // ★ 行高 —— 行的**中线**才是箭头的落点
  const fromY = fromTop + METHOD_ROW_H / 2;
  const toY = toTop + METHOD_ROW_H / 2;

  // ★ 起点行和终点行一样高 —— 说明是自调用，画不了箭头
  if (Math.abs(fromY - toY) < 0.5) return undefined;

  const trunkX = SELFREF_TRUNK_X;
  // ★ 箭头尖 —— 从主干水平指入，落在方法名前面一点
  const tipX = trunkX + SELFREF_ARROW_LEN;

  // ★ 路径：起点 → 水平到主干 → 垂直走到目标行 → 水平折返指入
  const d = [
    `M ${trunkX + SELFREF_ARROW_LEN} ${fromY}`,
    `L ${trunkX} ${fromY}`,
    `L ${trunkX} ${toY}`,
    `L ${tipX} ${toY}`,
  ].join(' ');

  return { d, tipX, tipY: toY };
}
