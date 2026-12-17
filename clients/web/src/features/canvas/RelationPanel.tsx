import { useEffect, useMemo, useState } from 'react';
import type React from 'react';
import type { RelationNode, RelationView } from '@/api/types';
import { api } from '@/api/client';
import {
  RelationCanvas,
  type CanvasDirection,
  type CanvasMount,
  type CanvasNodeMode,
} from '@/features/canvas/RelationCanvas';
import {
  DEFAULT_CANVAS_DISPLAY_CONFIG,
  filterCanvasByDisplay,
  readInitialCanvasDisplay,
  saveCanvasDisplay,
  updateCategoryDisplayRule,
  type CanvasDisplayConfig,
} from '@/domain/canvasDisplay';

/**
 * ★★★ v10/v17：节点的画布层身份 —— 数据体层 vs 支撑层要分开。
 *
 * ══════════════════════════════════════════════════════════════
 * 为什么需要这个函数
 * ══════════════════════════════════════════════════════════════
 *
 *   支撑层单元的 `role.layer` 是 `undefined`（它不属于三个链路层），
 *   但 `role.category` 是 `'support'`。
 *
 *   旧写法 `n.layer ?? (n.kind === 'table' ? 'table' : 'data')` 会把
 *   支撑层也归成 `'data'` → 画布上工具和数据体视觉上分不开。
 *
 * ★ v17：基础层的 category 改成了 'component' ——
 *   所以「支撑层」现在可以单靠 category 判定，不用再排除基础层。
 *
 * ★ 三种情况：
 *   ① 有 layer                → 三个链路层之一（entry/function/foundation）
 *   ② category='data'        → 'data'
 *   ③ category='support'      → 'support'（横切：工具 / 配置）
 *   ④ 表节点                  → 'table'
 *
 * ★★★ v28：补上 **未分类** ★★★
 *
 *   `category='unclassified'` 的单元**不能**塞进 'data' ——
 *   那是「规则判不出层归属」的东西，和「PO/VO/DTO」完全是两回事。
 *   混在一起会让人以为「它是数据体」，其实它只是「我们还不知道它是什么」。
 */
function canvasLayerOf(n: RelationNode): string {
  if (n.layer) return n.layer;
  if (n.kind === 'table') return 'table';
  if (n.role?.category === 'support') return 'support';
  if (n.role?.category === 'unclassified') return 'unclassified';
  return 'data';
}

/**
 * ★★★ v12：从方法签名里抽出**参数部分**。
 *
 *   `chat(AgentChatRequest, String): void` → `AgentChatRequest, String`
 *
 *   ★ 为什么单独抽：
 *     画布上 `name` 已经单独渲染了（`chat`），
 *     再显示整串签名就重复 —— 只补上「参数」这一段。
 *
 *   ★ 这一段正是用户要的关键信息：
 *     「入口层的方法 create(DTO) 里的 DTO 到底是哪个类」。
 */
function paramsOf(signature?: string): string | undefined {
  if (!signature) return undefined;
  const open = signature.indexOf('(');
  if (open < 0) return undefined;
  const close = signature.lastIndexOf(')');
  if (close < open) return undefined;
  const inner = signature.slice(open + 1, close).trim();
  // ★ 空参数列表（`()void`）→ 不显示
  return inner || undefined;
}

/**
 * ★★★ v31：**类框里的方法列表** —— 「同一个方法只显示一遍」。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 问题（真实案例 · KlineService#list）
 * ══════════════════════════════════════════════════════════════
 *
 *   画布上的类框里，`list` 出现了**两次**：
 *
 *     ┌────────────────────────────┐
 *     │ KlineService                │
 *     │ ● list()      ← method 槽位 │
 *     │   ...                       │
 *     │   list()      ← ❌ 又来了    │
 *     └────────────────────────────┘
 *
 *   ★ 根因（内核侧）：
 *     `list` 内部裸调用了 `loadRatioMap` / `applyQfq` / `queryStockName`
 *     → 这三个方法**也在链路上** → 各自成为一个方法节点；
 *     合并成类框时，`list` 从**别的节点的 siblings** 里漏了进来。
 *
 *   ★ 这里做**前端兜底**：
 *     内核已修（`mergeClasses.ts` 预占位中心方法名、
 *     `methodView.ts` 排除同类链路上方法），
 *     但前端**不依赖内核版本** ——
 *     老 facts / 老内核产出的数据也能正确显示。
 *
 * ★ 参数
 *   · `showHelper` —— 辅助方法开关（关掉 = 辅助方法完全不出现）
 */
export function methodsOf(
  n: RelationNode,
  showHelper = true,
): {
  id: string;
  name: string;
  active: boolean;
  signature?: string;
  params?: string;
  order?: number;
  helper?: boolean;
  onChain?: boolean;
  selfRefTarget?: boolean;
  parentCore?: string;
  isLastChild?: boolean;
}[] {
  const selfRefs = n.selfRefs ?? [];
  const selfRefTargets = new Set<string>(selfRefs.map((r) => r.to));

  const active = n.method
    ? [
        {
          id: n.method.id,
          name: n.method.name,
          active: true,
          signature: n.method.signature,
          params: paramsOf(n.method.signature),
          order: n.method.order,
          helper: n.method.helper,
          selfRefTarget: selfRefTargets.has(n.method.name),
        },
      ]
    : [];

  const siblings = (n.siblings ?? [])
    .filter((s) => s.name !== n.method?.name)
    .filter((s) => showHelper || !s.helper)
    .map((s) => ({
      id: s.id,
      name: s.name,
      active: false,
      signature: s.signature,
      params: paramsOf(s.signature),
      order: s.order,
      helper: s.helper,
      onChain: s.onChain,
      selfRefTarget: selfRefTargets.has(s.name),
    }));

  // 4-tier ordering:
  // 1. 当前选中的核心方法
  // 2. 当前核心方法调用的辅助方法
  // 3. 其他链路涉及的核心方法及其辅助方法
  // 4. 其他普通方法
  const placed = new Set<string>(active.map((m) => m.name));
  const result: ReturnType<typeof methodsOf> = [...active];

  const helpersCalledBy = (callerName: string) => {
    const calledNames = new Set(selfRefs.filter((r) => r.from === callerName).map((r) => r.to));
    return siblings.filter((s) => !placed.has(s.name) && s.helper && calledNames.has(s.name));
  };

  if (n.method) {
    const directHelpers = helpersCalledBy(n.method.name);
    directHelpers.forEach((h, idx) => {
      placed.add(h.name);
      result.push({
        ...h,
        parentCore: n.method!.name,
        isLastChild: idx === directHelpers.length - 1,
      });
    });
  }

  const chainCores = siblings.filter((s) => s.onChain && !s.helper && !placed.has(s.name));
  for (const core of chainCores) {
    placed.add(core.name);
    result.push(core);
    const subHelpers = helpersCalledBy(core.name);
    subHelpers.forEach((h, idx) => {
      placed.add(h.name);
      result.push({
        ...h,
        parentCore: core.name,
        isLastChild: idx === subHelpers.length - 1,
      });
    });
  }

  const rest = siblings
    .filter((s) => !placed.has(s.name))
    .sort((a, b) => Number(!!a.helper) - Number(!!b.helper) || (a.order ?? 0) - (b.order ?? 0));
  result.push(...rest);

  return result;
}

/**
 * ★★★ 关联面板 —— 「选中任意一个点，看它连着什么」。
 *
 * ══════════════════════════════════════════════════════════════
 * 核心能力
 * ══════════════════════════════════════════════════════════════
 *
 *   选中什么都能看：
 *     · 一个入口   → 它的功能层 → 功能层的基础层 → 层间流动的数据体
 *     · 一个功能层 → 它的入口层 + 它的基础层 + 相关数据体
 *     · 一个基础层 → 它的功能层 → 功能层的入口层 + 相关的表
 *     · 一个数据体 → 用到它的入口 / 功能 / 基础层的整条链路
 *
 * ══════════════════════════════════════════════════════════════
 * 两种呈现
 * ══════════════════════════════════════════════════════════════
 *
 *   画布  —— 网状关系，可缩放，可换方向（横向 / 纵向）
 *   分组  —— 按层摊开成列表，方便精读
 *
 *   两者用同一份数据 —— 切换不重新请求。
 */

export interface RelationPanelProps {
  memory?: import('@/features/explorer/ModuleExplorer').BrowseState;
  /** ★ 中心节点 id —— 单元 id / `entry:<id>` / `table:<key>` */
  centerId: string | null;
  /** 中心节点的显示名（树里点过来的） */
  centerLabel?: string;
  /** 点击节点（传 null 表示点击空白取消选中） */
  onSelectNode?: (id: string | null) => void;
  /** 打开单元详情 —— 保留 prop 兼容调用方 */
  onOpenUnit?: (unitId: string) => void;
  /**
   * ★ 双击画布节点 —— 让左边的树展开定位到这个对象。
   *
   *   不切换画布中心 —— 展开是「去看原始出处」，
   *   和「以它为中心重画关系」是两件不同的事。
   */
  onRevealInTree?: (id: string) => void;
  /** 外部联动高亮的节点 id 集合 */
  externalHighlightIds?: string[];
  focusedFeatureId?: string | null;
}

export function RelationPanel({
  memory,
  centerId,
  onSelectNode,
  onRevealInTree,
  externalHighlightIds, focusedFeatureId,
}: RelationPanelProps): React.ReactElement {
  const [view, setView] = useState<RelationView | null>(null);
  const focus = focusedFeatureId ? view?.featureFocus?.[focusedFeatureId] : undefined;
  const focusedMethods = useMemo(() => new Set(focus?.methods), [focus]);
  const focusedEdges = useMemo(() => focus && new Set(focus.edges.map(pair => JSON.stringify(pair))), [focus]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [scope, setScope] = useState<'core' | 'impact'>(memory?.scope ?? 'core');
  const [direction, setDirection] = useState<CanvasDirection>(memory?.direction ?? 'horizontal');
  const [nodeMode, setNodeMode] = useState<'minimal' | 'standard' | 'full'>('standard');

  useEffect(() => {
    if (!memory) setScope('core');
  }, [centerId, memory]);
  useEffect(() => {
    if (memory) { memory.direction = direction; memory.scope = scope; }
  }, [memory, scope, direction]);
  /** 画布挂载层显隐（数据体 / 支撑层），持久化至 localStorage */
  const [display, setDisplay] = useState<CanvasDisplayConfig>(() => {
    const saved = readInitialCanvasDisplay();
    return {
      ...DEFAULT_CANVAS_DISPLAY_CONFIG,
      data: { ...DEFAULT_CANVAS_DISPLAY_CONFIG.data, nodes: saved.data.nodes },
      support: { ...DEFAULT_CANVAS_DISPLAY_CONFIG.support, nodes: saved.support.nodes },
    };
  });

  useEffect(() => {
    saveCanvasDisplay(display);
  }, [display]);

  // ── 拉数据（仅挂载域节点开关变化或切换中心时重拉；细节裁剪在前端零延迟完成）──
  useEffect(() => {
    if (!centerId) {
      setView(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .relations(
        centerId,
        'standard',
        false,
        undefined,
        {
          nodeKind: 'class',
          data: display.data.nodes,
          support: display.support.nodes,
          methodEdges: false,
          helper: true,
          fields: true,
          mergeClasses: true,
        },
        scope,
      )
      .then((v) => {
        if (!cancelled) setView(v);
      })
      .catch((e: Error) => {
        if (!cancelled) setError(e.message);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [centerId, display.data.nodes, display.support.nodes, scope]);

  // ── 画布数据 ──
  const canvasData = useMemo(() => {
    if (!view) return { nodes: [], edges: [], mounts: [] as CanvasMount[] };

    // ★★★ 入口折叠 —— 数量太多时按**承载文件**归拢。
    //
    //   一个 Service 可能出现在几十条链路上（几十个接口共用它）。
    //   把它们平铺在画布上，别的层全被挤没了 ——
    //   但它们其实是「同一个 Controller 的接口」。
    //
    //   ★ v6：折叠依据从「路径前缀」改成「承载文件」——
    //     和左边树的分组**对齐**，画布上折叠出来的框 = 树里的组。
    //
    //   ★ 折叠框标签：`GET/POST RoleController`（原来 `GET/POST /api/pools/*`）
    const entryNodes = view.nodes.filter((n) => n.kind === 'entry');

    /**
     * ★ 按承载文件分组。
     *
     *   `RelationNode` 上没有 `ownerUnitId` —— 但入口节点的
     *   `file` 字段会带上承载文件路径（内核 v6 起补上），用它做 key。
     */
    const groupEntries = (): Map<string, typeof entryNodes> => {
      const map = new Map<string, typeof entryNodes>();
      for (const e of entryNodes) {
        // ★ 没有 file 的入口（理论上不该有）→ 退化成按 label 分组
        const key = e.file ?? `~${e.label}`;
        const arr = map.get(key) ?? [];
        arr.push(e);
        map.set(key, arr);
      }
      return map;
    };

    const byFile = groupEntries();
    const collapseEntries = entryNodes.length > 1 && byFile.size < entryNodes.length;

    /** 被折叠掉的入口 id → 折叠节点的 id */
    const collapsedTo = new Map<string, string>();
    const collapsedNodes: typeof view.nodes = [];
    if (collapseEntries) {
      for (const [file, list] of byFile) {
        const id = `entrygroup:${file}`;
        for (const e of list) collapsedTo.set(e.id, id);
        const methods = [...new Set(list.map((e) => e.label.split(' ')[0]).filter(Boolean))];
        // ★ 组名 = 文件名（去目录、去扩展名）
        const name = file.startsWith('~') ? (list[0]?.label ?? '入口') : fileNameOf(file);
        collapsedNodes.push({
          ...list[0]!,
          id,
          label: `${methods.join('/')} ${name}`,
          // ★ 没有 file 字段 —— 用它装副标题（渲染层读它当副标题）
          file: `${list.length} 个入口`,
        });
      }
    }

    // ★ 被折叠掉的入口不再单独出现
    const visible = view.nodes.filter(
      (n) => !(collapseEntries && n.kind === 'entry' && collapsedTo.has(n.id)),
    );

    // A cross-layer contract follows the implementations in this projection.
    // Resolve before windowing so scrolling cannot move the interface.
    const layers = new Map(visible.map(n => [n.id, canvasLayerOf(n)]));
    const implementations = new Map<string, Set<string>>();
    for (const edge of view.edges) {
      const layer = layers.get(edge.from);
      if (edge.kind !== 'implements' || !layer) continue;
      const owners = implementations.get(edge.to) ?? new Set<string>();
      owners.add(layer);
      implementations.set(edge.to, owners);
    }
    for (const [id, owners] of implementations) {
      if (owners.size === 1 || !owners.has(layers.get(id) ?? '')) {
        layers.set(id, [...owners].sort()[0]!);
      }
    }
    const rawNodes = [...visible, ...collapsedNodes].map((n) => ({
      id: n.id,
      label: n.label,
      layer: layers.get(n.id) ?? canvasLayerOf(n),
      kind: n.kind,
      unitKind: n.unitKind,
      sub: n.sub ?? n.file ?? (n.kind === 'table' ? `${n.columnCount ?? 0} 列` : undefined),
      fields: n.fields?.map((f) => ({
        name: f.name,
        type: f.type,
        required: f.required,
        comment: f.comment,
      })),
      selfRefs: n.selfRefs,
      rawNode: n,
    }));

    const mappedEdges = view.edges
      .map((e) => ({
        from: collapsedTo.get(e.from) ?? e.from,
        to: collapsedTo.get(e.to) ?? e.to,
        kind: e.kind,
        method: e.method,
        via: e.via,
      }))
      .filter(
        (e, i, arr) =>
          arr.findIndex(
            (x) =>
              x.from === e.from &&
              x.to === e.to &&
              x.kind === e.kind &&
              (x.method?.from ?? '') === (e.method?.from ?? '') &&
              (x.method?.to ?? '') === (e.method?.to ?? ''),
          ) === i,
      );

    const mappedMounts: CanvasMount[] = (view.mounts ?? []).map((m) => ({
      unitId: collapsedTo.get(m.unitId) ?? m.unitId,
      domain: m.domain,
      host: m.host ? (collapsedTo.get(m.host) ?? m.host) : undefined,
      from: m.from ? (collapsedTo.get(m.from) ?? m.from) : undefined,
      to: m.to ? (collapsedTo.get(m.to) ?? m.to) : undefined,
      kind: m.kind,
      via: m.via,
      fromMethod: m.fromMethod,
      toMethod: m.toMethod,
      hostMethod: m.hostMethod,
    }));

    return filterCanvasByDisplay({
      nodes: rawNodes,
      edges: mappedEdges,
      mounts: mappedMounts,
      focusId: collapsedTo.get(view.center.id) ?? view.center.id,
      display,
      buildMethods: methodsOf,
    });
  }, [view, display]);

  if (!centerId) {
    return (
      <div className="cb-board-empty">
        <div className="cb-board-empty-icon">◫</div>
        <p>在左边选一个东西</p>
        <p className="dim-hint">
          选<strong>入口</strong>看它的核心层和基础层；
          选<strong>核心</strong>看它的入口和基础层；
          选<strong>出口层</strong>看它的上层链路；
          选<strong>数据体</strong>看用到它的整条链路。
        </p>
      </div>
    );
  }

  if (loading && !view) {
    return <div className="empty">正在计算关联…</div>;
  }

  if (error) {
    return <div className="error-bar">{error}</div>;
  }

  if (!view) {
    return <div className="empty">没有关联信息</div>;
  }

  return (
    <div className="rp-panel">
      {/* 主体（仅保留画布视图） */}
      <RelationCanvas
          memory={memory}
          nodes={canvasData.nodes}
          edges={canvasData.edges}
          mounts={canvasData.mounts}
          focusId={view.featureFocus ? undefined : view.center.id}
          externalHighlightIds={focus?.nodes ?? externalHighlightIds}
          moduleMethods={view.featureFocus ? focusedMethods : undefined}
          externalEdges={focusedEdges}
          onHighlight={onSelectNode}
          /* ★★★ v12：高亮状态**移出面板层** ——
             高亮条被移除后，面板不再需要知道「谁被高亮了」；
             画布内部自己维护高亮（`RelationCanvas.highlighted`）。 */
          onRevealInTree={onRevealInTree}
          direction={direction}
          onDirectionChange={setDirection}
          nodeMode={nodeMode as CanvasNodeMode}
          toolbarExtra={
            <div className="rp-toolbar-extras">
              <div className="rp-mode" title="统一控制画布内所有节点的展示深度">
                <button
                  type="button"
                  className={`rp-mode-btn ${nodeMode === 'minimal' ? 'active' : ''}`}
                  title="仅显示类名，可点击任意节点右上角按需展开"
                  onClick={() => setNodeMode('minimal')}
                >
                  精简链路
                </button>
                <button
                  type="button"
                  className={`rp-mode-btn ${nodeMode === 'standard' ? 'active' : ''}`}
                  title="显示类名与链路关联方法，数据体完整显示字段，可按需展开节点"
                  onClick={() => setNodeMode('standard')}
                >
                  标准链路
                </button>
                <button
                  type="button"
                  className={`rp-mode-btn ${nodeMode === 'full' ? 'active' : ''}`}
                  title="展开所有节点的功能方法与辅助方法，数据体完整显示字段"
                  onClick={() => {
                    setNodeMode('full');
                    setDisplay((prev) => updateCategoryDisplayRule(prev, 'support', { nodes: true }));
                  }}
                >
                  完整链路
                </button>
              </div>

              <div className="rp-layer-toggles">
                <button
                  type="button"
                  className={`rp-layer-toggle ${display.data.nodes ? 'active' : ''}`}
                  title="显示或隐藏数据体节点（DTO / VO / PO）"
                  onClick={() =>
                    setDisplay((prev) =>
                      updateCategoryDisplayRule(prev, 'data', { nodes: !prev.data.nodes }),
                    )
                  }
                >
                  <i className={`rp-cat-dot rc-cat-data ${display.data.nodes ? 'on' : ''}`} />
                  <span>数据体</span>
                </button>
                <button
                  type="button"
                  className={`rp-layer-toggle ${display.support.nodes ? 'active' : ''}`}
                  title="显示或隐藏支撑层节点（工具类 / 转换器 / 配置等）"
                  onClick={() =>
                    setDisplay((prev) =>
                      updateCategoryDisplayRule(prev, 'support', { nodes: !prev.support.nodes }),
                    )
                  }
                >
                  <i className={`rp-cat-dot rc-cat-support ${display.support.nodes ? 'on' : ''}`} />
                  <span>支撑层</span>
                </button>
              </div>

              {(view.relatedChains?.some((c) => !c.core) || scope === 'impact') && (
                <div className="rp-mode" title="切换只看当前核心主链或展开全部跨模块关联链路">
                  <button
                    type="button"
                    className={`rp-mode-btn ${scope === 'core' ? 'active' : ''}`}
                    onClick={() => setScope('core')}
                  >
                    核心主链
                  </button>
                  <button
                    type="button"
                    className={`rp-mode-btn ${scope === 'impact' ? 'active' : ''}`}
                    onClick={() => setScope('impact')}
                  >
                    全部关联
                    {(() => {
                      const extra = view.relatedChains?.filter((c) => !c.core).length ?? 0;
                      return extra > 0 ? ` (+${extra})` : '';
                    })()}
                  </button>
                </div>
              )}
            </div>
          }
        />
    </div>
  );
}

// ══════════════════════════════════════════════════════════
// 辅助
// ══════════════════════════════════════════════════════════

/**
 * ★ 文件路径 → 文件名（去目录、去扩展名）。
 *
 *   `attribution-auth/src/main/java/.../RoleController.java`
 *     → `RoleController`
 *   `src/context/bar/api/router/config.py`
 *     → `config`
 */
function fileNameOf(file: string): string {
  const parts = file.replace(/\\/g, '/').split('/');
  const last = parts[parts.length - 1] ?? file;
  return last.replace(/\.[^.]+$/, '') || last;
}
