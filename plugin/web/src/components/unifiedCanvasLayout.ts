import type { FunctionalChain } from '../api/types';

export interface CondensedChainNode {
  id: string;
  label: string;
  moduleId: string;
  projectId: string;
  stack: string;
  entryText?: string;
  entryExtra: number;
  functionText?: string;
  foundationText?: string;
  foundationExtra: number;
  chain: FunctionalChain;
}

export interface UnifiedModuleNode {
  id: string;
  key: string;
  title: string;
  projectId: string;
  stack?: string;
  status?: string;
  chains: CondensedChainNode[];
}

export interface UnifiedRawEdge {
  id: string;
  fromModuleId: string;
  toModuleId: string;
  fromChainId?: string;
  toChainId?: string;
  kind: 'call' | 'shared-table' | 'depends';
  label?: string;
}

export interface PositionedBox {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface PositionedModule extends PositionedBox {
  module: UnifiedModuleNode;
  expanded: boolean;
  children: Array<PositionedBox & { item: CondensedChainNode }>;
}

export interface VisibleUnifiedEdge {
  id: string;
  fromId: string;
  toId: string;
  kind: UnifiedRawEdge['kind'];
  label?: string;
  fromBox: PositionedBox;
  toBox: PositionedBox;
}

export const MODULE_COLLAPSED_W = 228;
export const MODULE_COLLAPSED_H = 96;
export const CHAIN_CARD_W = 248;
export const CHAIN_CARD_H = 104;
const MODULE_HEAD_H = 40;
const MODULE_PAD = 16;
const INNER_GAP_X = 16;
const INNER_GAP_Y = 14;
const OUTER_GAP_X = 64;
const OUTER_GAP_Y = 44;
const CANVAS_PAD = 32;

function shortName(idOrName: string): string {
  const withoutArity = idOrName.replace(/@\d+$/, '');
  const hashIdx = withoutArity.indexOf('#');
  if (hashIdx >= 0) {
    const unitPart = withoutArity.slice(0, hashIdx);
    const methodPart = withoutArity.slice(hashIdx + 1);
    const cls = shortName(unitPart);
    return `${cls}.${methodPart}`;
  }
  const seg = withoutArity.split(/[:/\\]/).pop() || withoutArity;
  if (/\.(vue|ts|tsx|js|jsx|py|java)$/i.test(seg)) return seg;
  return seg.split('.').pop() || seg;
}

/**
 * 将 FunctionalChain 浓缩为 L2 功能链路 Node（3~4 行：入口 / 功能 / 基础）。
 * 隐藏支撑层、数据体与辅助方法；同层多节点收敛为 +N；缺层自然省略。
 */
export function condenseFunctionalChain(
  fc: FunctionalChain,
  moduleId: string,
): CondensedChainNode {
  const primaryEntries = fc.entries.filter((e) => !e.indirect);
  const entryList = primaryEntries.length > 0 ? primaryEntries : fc.entries;
  const firstEntry = entryList[0];
  let entryText: string | undefined;
  if (firstEntry) {
    if (fc.stack === 'vue' && firstEntry.path) {
      entryText = firstEntry.path;
    } else if (firstEntry.ownerUnitId) {
      entryText = shortName(firstEntry.ownerUnitId);
    } else {
      entryText = firstEntry.label;
    }
  }
  const entryExtra = Math.max(0, entryList.length - 1);

  const functionText =
    fc.anchorKind === 'function'
      ? fc.anchorMethod
        ? `${shortName(fc.anchorUnitId)}.${fc.anchorMethod}`
        : shortName(fc.anchorUnitId)
      : undefined;

  const firstFoundation = fc.foundations[0];
  const foundationText = firstFoundation
    ? firstFoundation.label || shortName(firstFoundation.unitId)
    : undefined;
  const foundationExtra = Math.max(0, fc.foundations.length - 1);

  return {
    id: fc.id,
    label: fc.label,
    moduleId,
    projectId: fc.projectId,
    stack: fc.stack,
    entryText,
    entryExtra,
    functionText,
    foundationText,
    foundationExtra,
    chain: fc,
  };
}

/**
 * 计算 L3 业务模块容器（收起 / 展开含 L2 子节点）的统一画布布局。
 * 无依赖关系时自动按网格整齐排列；支持用户拖拽后的自定义坐标覆盖。
 */
export function layoutUnifiedModules(
  modules: UnifiedModuleNode[],
  edges: UnifiedRawEdge[],
  expandedModuleIds: ReadonlySet<string>,
  customPositions?: Record<string, { x: number; y: number }>,
): {
  modules: PositionedModule[];
  boxesById: Map<string, PositionedBox>;
  w: number;
  h: number;
} {
  if (modules.length === 0) {
    return { modules: [], boxesById: new Map(), w: 600, h: 360 };
  }

  // 1. 先算每个模块收起/展开后的尺寸
  const sized = modules.map((m) => {
    const expanded = expandedModuleIds.has(m.id);
    if (!expanded) {
      return { module: m, expanded: false, w: MODULE_COLLAPSED_W, h: MODULE_COLLAPSED_H, cols: 0, rows: 0 };
    }
    const count = Math.max(1, m.chains.length);
    const cols = count <= 1 ? 1 : count <= 4 ? 2 : 3;
    const rows = Math.ceil(count / cols);
    const w = MODULE_PAD * 2 + cols * CHAIN_CARD_W + (cols - 1) * INNER_GAP_X;
    const h = MODULE_HEAD_H + MODULE_PAD * 2 + rows * CHAIN_CARD_H + (rows - 1) * INNER_GAP_Y;
    return { module: m, expanded: true, w, h, cols, rows };
  });

  // 2. 拓扑分层（有依赖按层排，无依赖自动按网格排）
  const inDegree = new Map<string, number>();
  const outAdj = new Map<string, string[]>();
  const modIds = new Set(modules.map((m) => m.id));
  for (const m of modules) {
    inDegree.set(m.id, 0);
    outAdj.set(m.id, []);
  }
  for (const e of edges) {
    if (!modIds.has(e.fromModuleId) || !modIds.has(e.toModuleId) || e.fromModuleId === e.toModuleId) continue;
    outAdj.get(e.fromModuleId)!.push(e.toModuleId);
    inDegree.set(e.toModuleId, (inDegree.get(e.toModuleId) ?? 0) + 1);
  }

  const levelOf = new Map<string, number>();
  const queue = modules.filter((m) => (inDegree.get(m.id) ?? 0) === 0).map((m) => m.id);
  for (const id of queue) levelOf.set(id, 0);
  let qi = 0;
  while (qi < queue.length) {
    const cur = queue[qi++]!;
    const curLv = levelOf.get(cur) ?? 0;
    for (const nxt of outAdj.get(cur) ?? []) {
      const nextLv = Math.max(levelOf.get(nxt) ?? 0, curLv + 1);
      levelOf.set(nxt, nextLv);
      inDegree.set(nxt, (inDegree.get(nxt) ?? 1) - 1);
      if ((inDegree.get(nxt) ?? 0) <= 0) queue.push(nxt);
    }
  }
  for (const m of modules) {
    if (!levelOf.has(m.id)) levelOf.set(m.id, 0);
  }

  const hasEdges = edges.some((e) => modIds.has(e.fromModuleId) && modIds.has(e.toModuleId) && e.fromModuleId !== e.toModuleId);
  const positioned: PositionedModule[] = [];
  const boxesById = new Map<string, PositionedBox>();

  if (!hasEdges) {
    // 无模块间依赖：自适应网格排列
    const maxCols = expandedModuleIds.size > 0 ? 2 : 3;
    let cursorX = CANVAS_PAD;
    let cursorY = CANVAS_PAD;
    let rowMaxH = 0;
    let col = 0;
    for (const s of sized) {
      if (col >= maxCols) {
        col = 0;
        cursorX = CANVAS_PAD;
        cursorY += rowMaxH + OUTER_GAP_Y;
        rowMaxH = 0;
      }
      const custom = customPositions?.[s.module.id];
      const x = custom ? custom.x : cursorX;
      const y = custom ? custom.y : cursorY;
      const children = s.expanded
        ? s.module.chains.map((ch, idx) => {
            const c = idx % s.cols;
            const r = Math.floor(idx / s.cols);
            const cx = x + MODULE_PAD + c * (CHAIN_CARD_W + INNER_GAP_X);
            const cy = y + MODULE_HEAD_H + MODULE_PAD + r * (CHAIN_CARD_H + INNER_GAP_Y);
            const box = { id: ch.id, x: cx, y: cy, w: CHAIN_CARD_W, h: CHAIN_CARD_H, item: ch };
            boxesById.set(ch.id, box);
            return box;
          })
        : [];
      const modBox: PositionedModule = { id: s.module.id, x, y, w: s.w, h: s.h, module: s.module, expanded: s.expanded, children };
      positioned.push(modBox);
      boxesById.set(s.module.id, modBox);
      cursorX += s.w + OUTER_GAP_X;
      rowMaxH = Math.max(rowMaxH, s.h);
      col += 1;
    }
  } else {
    // 有模块依赖：按拓扑列从左向右排列
    const byCol = new Map<number, typeof sized>();
    for (const s of sized) {
      const col = levelOf.get(s.module.id) ?? 0;
      const arr = byCol.get(col) ?? [];
      arr.push(s);
      byCol.set(col, arr);
    }
    const cols = [...byCol.keys()].sort((a, b) => a - b);
    let cursorX = CANVAS_PAD;
    for (const col of cols) {
      const items = byCol.get(col) ?? [];
      const colW = Math.max(...items.map((i) => i.w));
      let cursorY = CANVAS_PAD;
      for (const s of items) {
        const custom = customPositions?.[s.module.id];
        const x = custom ? custom.x : cursorX;
        const y = custom ? custom.y : cursorY;
        const children = s.expanded
          ? s.module.chains.map((ch, idx) => {
              const c = idx % s.cols;
              const r = Math.floor(idx / s.cols);
              const cx = x + MODULE_PAD + c * (CHAIN_CARD_W + INNER_GAP_X);
              const cy = y + MODULE_HEAD_H + MODULE_PAD + r * (CHAIN_CARD_H + INNER_GAP_Y);
              const box = { id: ch.id, x: cx, y: cy, w: CHAIN_CARD_W, h: CHAIN_CARD_H, item: ch };
              boxesById.set(ch.id, box);
              return box;
            })
          : [];
        const modBox: PositionedModule = { id: s.module.id, x, y, w: s.w, h: s.h, module: s.module, expanded: s.expanded, children };
        positioned.push(modBox);
        boxesById.set(s.module.id, modBox);
        cursorY += s.h + OUTER_GAP_Y;
      }
      cursorX += colW + OUTER_GAP_X;
    }
  }

  const maxX = Math.max(600, ...positioned.map((m) => m.x + m.w + CANVAS_PAD));
  const maxY = Math.max(360, ...positioned.map((m) => m.y + m.h + CANVAS_PAD));
  return { modules: positioned, boxesById, w: maxX, h: maxY };
}

/**
 * P23 动态连线转换：
 * - 两模块均收起：模块 → 模块
 * - 一端展开、一端收起：功能链路 → 模块（或 模块 → 功能链路）
 * - 两端均展开：功能链路 → 功能链路
 */
export function resolveVisibleUnifiedEdges(
  modules: UnifiedModuleNode[],
  rawEdges: UnifiedRawEdge[],
  expandedModuleIds: ReadonlySet<string>,
  boxesById: Map<string, PositionedBox>,
): VisibleUnifiedEdge[] {
  const firstChainOf = new Map<string, string>();
  for (const m of modules) {
    if (m.chains[0]) firstChainOf.set(m.id, m.chains[0].id);
  }

  const seen = new Set<string>();
  const out: VisibleUnifiedEdge[] = [];

  for (const e of rawEdges) {
    const fromExpanded = expandedModuleIds.has(e.fromModuleId);
    const toExpanded = expandedModuleIds.has(e.toModuleId);

    const fromId =
      fromExpanded && (e.fromChainId || firstChainOf.get(e.fromModuleId))
        ? (e.fromChainId && boxesById.has(e.fromChainId) ? e.fromChainId : firstChainOf.get(e.fromModuleId)!)
        : e.fromModuleId;

    const toId =
      toExpanded && (e.toChainId || firstChainOf.get(e.toModuleId))
        ? (e.toChainId && boxesById.has(e.toChainId) ? e.toChainId : firstChainOf.get(e.toModuleId)!)
        : e.toModuleId;

    if (fromId === toId) continue;
    const dedupKey = `${fromId}->${toId}:${e.kind}`;
    if (seen.has(dedupKey)) continue;
    seen.add(dedupKey);

    const fromBox = boxesById.get(fromId);
    const toBox = boxesById.get(toId);
    if (!fromBox || !toBox) continue;

    out.push({
      id: `${e.id}:${dedupKey}`,
      fromId,
      toId,
      kind: e.kind,
      label: e.label,
      fromBox,
      toBox,
    });
  }

  return out;
}
