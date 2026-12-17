import { useState } from 'react';
import type React from 'react';
import type { FunctionalChain } from '@/api/types';
import type { ProjectModule } from '@/domain/projectModules';
import { useAppState } from '@/state/context';
import {
  buildProjectTree,
  CATEGORY_META,
  unitKindLabel,
  type ProjectTree,
  type TreeGroup,
  type TreeInterfaceImplRef,
  type TreeInterfaceRef,
  type TreeItem,
} from '@/domain/projectTree';
import {
  InterfaceNavPopover,
  type InterfacePopoverState,
} from './InterfaceNavPopover';

/**
 * ★★★ v18：选中树节点时，**传什么 id 给内核**。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 为什么要抽出来
 * ══════════════════════════════════════════════════════════════
 *
 *   这是一个**纯函数**（没有 React 状态），可单测 ——
 *   而它决定了画布展示的是「一条链路」还是「整个类的引用」。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 核心规则：方法项要传**方法 id**，不是单元 id
 * ══════════════════════════════════════════════════════════════
 *
 *   ★ 老行为（v7）：`centerId = item.unitId`
 *     —— 传给内核的是**单元 id**（`PoolController`，不带 `#`）。
 *     内核据此判定「这是类级中心」→ 走**类级 BFS**（文件级引用边）→
 *     把这个 Controller 的**所有**引用单元都拉进来。
 *
 *   ★★ 用户的原话：
 *     「当前我选中一个 controller 的一个方法，
 *       会显示这个 controller 所有方法关联的 service」
 *
 *     —— 正是这个 bug：点 list()，collect() 调的 service 也冒出来了。
 *
 *   ★ 新行为：`centerId = item.id`（`PoolController#list`）
 *     —— 内核识别到 `#` → 走**方法级 BFS**（方法级调用边）→
 *     只显示这个方法真正走过的链路。
 *
 *   ★ 兼容性：内核在方法 id 解析不出来时会自动降级回类级，
 *     所以老数据（方法不存在 / 扫描过期）也不会 404。
 *
 * @param item 树节点
 * @returns 传给内核的中心 id + 显示名
 */
export function pickTreeTarget(item: TreeItem): { centerId: string; label: string } {
  // ★ 方法项 —— 用**方法 id**（带 `#`）
  if (item.kind === 'method' && item.id.includes('#')) {
    return {
      centerId: item.id,
      label: `${item.label}  ·  ${item.sub ?? ''}`.trim(),
    };
  }
  // ★ 其它（单元 / 入口 / 表）—— 用它自己的 id
  return { centerId: item.id, label: item.label };
}

// ══════════════════════════════════════════════════════════
// 数据聚合
// ══════════════════════════════════════════════════════════

/** 一个工程在树里的全部内容。 */
export interface ProjectNode {
  id: string;
  name: string;
  stacks: string[];
  path?: string;
  unitCount: number;
  tree: ProjectTree;
  errors?: string[];
}

export function buildProjectTrees(state: ReturnType<typeof useAppState>): ProjectNode[] {
  const units = state.units ?? [];
  const entries = state.entries ?? [];
  const statusProjects = state.status?.projects ?? [];

  // ── 工程元信息 ──
  const metaById = new Map<string, { name?: string; stacks: string[]; path?: string }>();
  for (const p of state.projects ?? []) {
    metaById.set(p.id, {
      name: p.name,
      stacks: p.stacks ?? [],
      path: p.absolutePath ?? p.path,
    });
  }
  for (const p of statusProjects) {
    const prev = metaById.get(p.id);
    metaById.set(p.id, {
      name: prev?.name ?? p.id,
      stacks: prev?.stacks ?? [],
      path: prev?.path,
    });
  }

  const projectIds = new Set<string>([
    ...metaById.keys(),
    ...units.map((u) => u.projectId),
    ...entries.map((e) => e.projectId),
  ]);

  const out: ProjectNode[] = [];
  for (const id of projectIds) {
    const meta = metaById.get(id);
    const pUnits = units.filter((u) => u.projectId === id);
    const pEntries = entries.filter((e) => e.projectId === id);
    const pStatus = statusProjects.find((p) => p.id === id);

    const tree = buildProjectTree({
      projectId: id,
      units: pUnits,
      entries: pEntries,
      tables: state.tables ?? [],
      links: state.links ?? [],
    });

    out.push({
      id,
      name: meta?.name || id,
      stacks: meta?.stacks.length
        ? meta.stacks
        : [...new Set(pUnits.map((u) => u.stack))],
      path: meta?.path,
      unitCount: pStatus?.unitCount ?? pUnits.length,
      tree,
      errors: pStatus?.errors,
    });
  }

  // 排序：单元多的在前
  return out.sort((a, b) => b.unitCount - a.unitCount);
}

// ══════════════════════════════════════════════════════════
// 左：工程树
// ══════════════════════════════════════════════════════════

interface ProjectBranchProps {
  project: ProjectNode;
  modules: ProjectModule[];
  activeModuleKey: string | null;
  activeFeatureId?: string | null;
  onModule: (item: ProjectModule, chain?: FunctionalChain) => void;
  onOverview: (id: string) => void;
  overviewActive: boolean;
  open: Set<string>;
  toggle: (id: string) => void;
  selected: string | null;
  /** ★ 被双击定位到的节点 —— 临时高亮 */
  revealed: string | null;
  onSelect: (item: TreeItem) => void;
  onRevealUnit?: (nodeId: string) => void;
  onRemove?: (id: string, name: string) => void;
}

export function ProjectBranch({
  project,
  modules, activeModuleKey, activeFeatureId, onModule, onOverview, overviewActive,
  open,
  toggle,
  selected,
  revealed,
  onSelect,
  onRevealUnit,
  onRemove,
}: ProjectBranchProps): React.ReactElement {
  const [ifacePopover, setIfacePopover] = useState<InterfacePopoverState | null>(null);
  const p = project;
  const isOpen = open.has(p.id);
  const baseKey = `${p.id}:base`;
  const moduleKey = p.id + ":modules";
  const isBaseOpen = open.has(baseKey);

  const stackLabel = p.stacks.map(stackName).join(' / ') || '未知技术栈';

  return (
    <section className="cb-project">
      {/* ★ 用 button —— 键盘可达，自动化也能定位
          ★ title 挂绝对路径 —— 路径是「偶尔要看」的信息 */}
      <div className="cb-root-row">
        <button
          type="button"
          className="cb-root"
          title={p.path ? `${p.name} — ${p.path}` : p.name}
          aria-expanded={isOpen}
          onClick={() => isOpen ? toggle(p.id) : onOverview(p.id)}
        >
          <span className="cb-caret">{isOpen ? '▾' : '▸'}</span>
          <span className="cb-root-name">{p.name}</span>
          <span className="cb-root-stack">{stackLabel}</span>
          <span className="cb-root-stats">{p.unitCount} 单元</span>
        </button>
        {onRemove && (
          <button
            type="button"
            className="btn-icon sm cb-root-del"
            title={`移除工程「${p.name}」`}
            onClick={() => onRemove(p.id, p.name)}
          >
            ×
          </button>
        )}
      </div>

      {isOpen && (
        <div className="cb-children">
          <Group id={moduleKey} label="业务模块" count={modules.filter(m => m.domain).length}
            onVisit={() => onOverview(p.id)} active={overviewActive}
            open={open} toggle={toggle}>
            {!modules.length && <div className="ov-none">暂无业务模块或功能链路</div>}
            {modules.map(item => {
              const mod = item.domain;
              const active = activeModuleKey === item.key;
              const names = new Map(mod?.chainIds?.map(ref => [ref.chainId, ref.name?.trim()]));
              return (
                <div className="cb-group" key={item.key}>
                  <div style={{ display: 'flex', alignItems: 'center' }}>
                    <button type="button" className="cb-caret cb-module-toggle" aria-expanded={open.has(item.key)}
                      aria-label={`展开或收起${mod?.name ?? '未归类'}`} onClick={() => toggle(item.key)}>
                      {open.has(item.key) ? '▾' : '▸'}
                    </button>
                    <button type="button" style={{ flex: 1, minWidth: 0 }}
                      className={'cb-group-head' + (active && !activeFeatureId ? ' selected' : '')}
                      title={mod?.summary ?? mod?.name ?? mod?.id ?? '未归类功能链路'}
                      onClick={() => onModule(item)}>
                      <span className="cb-group-name">{mod?.name ?? mod?.id ?? '未归类'}</span>
                      {mod?.status === 'automatic' && <span className="cb-group-sub">自动</span>}
                      {mod?.confirmedBy === 'agent' && <span className="cb-group-sub" title={mod.rationale}>Agent</span>}
                      {mod?.confirmedBy === 'human' && <span className="cb-group-sub">人工</span>}
                      <span className="cb-group-count">{item.chains.length}</span>
                    </button>
                  </div>
                  {open.has(item.key) && item.chains.map(fc => (
                    <button key={fc.id} type="button" title={fc.label}
                      className={'cb-item cat-function' + (active && activeFeatureId === fc.id ? ' selected' : '')}
                      aria-current={active && activeFeatureId === fc.id ? 'true' : undefined}
                      onClick={() => onModule(item, fc)}>
                      <span className="cb-item-label">{names.get(fc.id) || fc.label}</span>
                    </button>
                  ))}
                </div>
              );
            })}
          </Group>
          {/* ── 目录 1：基础分类（静态分类 + Agent 强化）── */}
          <div className="cb-branch">
            <button
              type="button"
              className="cb-branch-head"
              aria-expanded={isBaseOpen}
              onClick={() => toggle(baseKey)}
            >
              <span className="cb-caret">{isBaseOpen ? '▾' : '▸'}</span>
              <span className="cb-branch-label">基础分类</span>
              <span className="cb-branch-count">{p.unitCount}</span>
            </button>
            {isBaseOpen && (
              <div className="cb-branch-body">
                {p.tree.categories.map((cat) => (
                  <CategoryBranch
                    key={cat.category}
                    projectId={p.id}
                    category={cat}
                    open={open}
                    toggle={toggle}
                    selected={selected}
                    revealed={revealed}
                    onSelect={onSelect}
                    onOpenInterfacePopover={setIfacePopover}
                  />
                ))}
                {p.errors && p.errors.length > 0 && (
                  <Group
                    id={`${p.id}:errors`}
                    label="扫描问题"
                    count={p.errors.length}
                    open={open}
                    toggle={toggle}
                  >
                    {open.has(`${p.id}:errors`) && (
                      <ul className="cb-errors">
                        {p.errors.map((err, i) => (
                          <li key={i} className="cb-error">
                            {err}
                          </li>
                        ))}
                      </ul>
                    )}
                  </Group>
                )}
              </div>
            )}
          </div>


        </div>
      )}
      {ifacePopover && (
        <InterfaceNavPopover
          state={ifacePopover}
          onClose={() => setIfacePopover(null)}
          onSelectInterfaceGraph={(unitItem) => onSelect(unitItem)}
          onSelectMethod={(methodItem) => onSelect(methodItem)}
          onLocateImpl={(impl: TreeInterfaceImplRef) => {
            onSelect(impl.unitItem);
            onRevealUnit?.(impl.id);
          }}
        />
      )}
    </section>
  );
}

/**
 * ★ 分类分支 —— 一类（入口 / 功能 / 基础设施 / 数据体）。
 */
function CategoryBranch({
  projectId,
  category,
  open,
  toggle,
  selected,
  revealed,
  onSelect,
  onOpenInterfacePopover,
}: {
  projectId: string;
  category: ProjectTree['categories'][number];
  open: Set<string>;
  toggle: (id: string) => void;
  selected: string | null;
  revealed: string | null;
  onSelect: (item: TreeItem) => void;
  onOpenInterfacePopover: (state: InterfacePopoverState) => void;
}): React.ReactElement {
  const id = `${projectId}:cat:${category.category}`;
  const isOpen = open.has(id);
  const meta = CATEGORY_META.find((m) => m.category === category.category)!;

  return (
    <div className="cb-branch">
      <button
        type="button"
        className="cb-branch-head"
        aria-expanded={isOpen}
        onClick={() => toggle(id)}
        title={meta.hint}
      >
        <span className="cb-caret">{isOpen ? '▾' : '▸'}</span>
        <span className={`cb-cat-icon cat-${category.category}`}>{meta.icon}</span>
        <span className="cb-branch-label">{category.label}</span>
        <span className="cb-branch-count">{category.count}</span>
      </button>

      {isOpen && (
        <div className="cb-branch-body">
          {category.groups.length === 0 && <div className="ov-none">这一类没有内容</div>}
          {category.groups.map((g) => (
            <GroupBranch
              key={g.id}
              group={g}
              open={open}
              toggle={toggle}
              selected={selected}
              revealed={revealed}
              onSelect={onSelect}
              onOpenInterfacePopover={onOpenInterfacePopover}
            />
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * ★ 分组分支 —— 实现类为主体，方法为核心内容，接口为关联导航。
 */
function GroupBranch({
  group,
  open,
  toggle,
  selected,
  revealed,
  onSelect,
  onOpenInterfacePopover,
}: {
  group: TreeGroup;
  open: Set<string>;
  toggle: (id: string) => void;
  selected: string | null;
  revealed: string | null;
  onSelect: (item: TreeItem) => void;
  onOpenInterfacePopover: (state: InterfacePopoverState) => void;
}): React.ReactElement {
  const isOpen = open.has(group.id);
  const helperKey = `${group.id}:helpers`;
  const helpersOpen = open.has(helperKey);

  function renderMethodRow(item: TreeItem) {
    const declaration = group.contractMethods?.[item.id];
    const row = (
      <ItemRow
        key={item.id}
        item={item}
        selected={selected === item.id}
        revealed={revealed === item.id}
        onSelect={() => onSelect(item)}
      />
    );
    if (!declaration) return row;
    const matches = group.interfaces?.filter(i => i.declarations[item.id]) ?? [];
    return (
      <div key={item.id} className="cb-contract-method">
        {row}
        <button
          type="button"
          className={'cb-contract-link cb-hover-action' + (selected === declaration.id ? ' selected' : '')}
          title={`查看接口声明 · ${matches.map(i => i.label).join('、')}`}
          aria-label={`查看 ${declaration.label} 的接口声明`}
          onClick={e => {
            if (matches.length < 2) return onSelect(declaration);
            onOpenInterfacePopover({
              interfaces: matches.map(i => ({ ...i, methods: [i.declarations[item.id]!] })),
              activeIndex: 0,
              currentUnitId: item.unitId!,
              anchorRect: e.currentTarget.getBoundingClientRect(),
            });
          }}
        >
          I↗
        </button>
      </div>
    );
  }

  // ── 单元类 / 独立接口分组（入口 / 核心 / 出口 / 支撑 / 未分类）──
  const unitItem = group.by !== 'owner' ? group.items.find((it) => it.kind === 'unit') : undefined;
  if (unitItem && (group.contract || group.interfaces?.length || !unitKindLabel(group.unitKind))) {
    const interfaces: TreeInterfaceRef[] = group.interfaces ?? [];
    const childItems = group.items.filter((it) => it.kind !== 'unit');
    const primaryMethods = childItems.filter((it) => !it.helper);
    const helperMethods = childItems.filter((it) => Boolean(it.helper));
    const isInterface = Boolean(group.contract);
    const isSelected = selected === unitItem.id || revealed === unitItem.id;
    const showSub = Boolean(group.sub && group.sub !== group.file);
    const groupTitle = group.file
      ? (showSub ? `${group.file} —— ${group.sub}` : group.file)
      : (group.sub ? `${group.label} —— ${group.sub}` : group.label);

    const openPopoverAt = (el: HTMLElement, activeIndex: number) => {
      const rect = el.getBoundingClientRect();
      onOpenInterfacePopover({
        interfaces,
        activeIndex,
        currentUnitId: unitItem.id,
        anchorRect: { top: rect.top, left: rect.left, right: rect.right, bottom: rect.bottom },
      });
    };

    return (
      <div className={`cb-group cb-unit-group ${isInterface ? 'is-interface' : 'is-class'}`}>
        <div className={`cb-unit-head ${isSelected ? 'selected' : ''} ${revealed === unitItem.id ? 'revealed' : ''}`}>
          <button
            type="button"
            className="cb-caret cb-module-toggle"
            aria-expanded={isOpen}
            aria-label={`展开或收起${group.label}`}
            onClick={() => toggle(group.id)}
          >
            {isOpen ? '▾' : '▸'}
          </button>
          <button
            type="button"
            data-node-id={unitItem.id}
            className="cb-unit-main"
            title={groupTitle}
            onClick={() => {
              onSelect(unitItem);
              if (!isOpen) toggle(group.id);
            }}
          >
            <span className={`cb-sym-icon ${isInterface ? 'is-interface' : 'is-class'}`}>
              {isInterface ? 'I' : 'C'}
            </span>
            <span className="cb-group-name">{group.label}</span>
          </button>
          {group.unimplemented && (
            <span className="cb-unimpl-tag" title="未发现本地实现类">
              无实现
            </span>
          )}
          {interfaces.length > 0 && (
            <button
              type="button"
              className="cb-iface-badge"
              title={`查看关联接口：${interfaces.map((i) => i.label).join('、')}`}
              aria-label={`查看 ${group.label} 关联的接口`}
              onClick={(e) => {
                e.stopPropagation();
                openPopoverAt(e.currentTarget, 0);
              }}
            >
              I{interfaces.length > 1 ? ` ${interfaces.length}` : ''}
            </button>
          )}
        </div>

        {isOpen && (
          <div className="cb-group-body cb-unit-body">
            {interfaces.map((iface, idx) => (
              <button
                key={iface.id}
                type="button"
                data-node-id={JSON.stringify([group.id, iface.id])}
                className={`cb-iface-inline ${selected === iface.id || selected?.startsWith(iface.id + '#') ||
                  revealed === JSON.stringify([group.id, iface.id]) ? 'selected' : ''}`}
                title={`点击查看接口 ${iface.label} 的全部实现（${iface.implementations.length}）`}
                onClick={(e) => openPopoverAt(e.currentTarget, idx)}
              >
                <span className="cb-iface-diamond">◇</span>
                <span className="cb-iface-inline-name">{iface.label}</span>
                {iface.implementations.length > 1 && (
                  <span className="cb-iface-inline-count">{iface.implementations.length} 实现</span>
                )}
              </button>
            ))}

            {primaryMethods.map((item) => renderMethodRow(item))}

            {helperMethods.length > 0 && (
              <div className="cb-helpers-section">
                <button
                  type="button"
                  className="cb-helpers-toggle"
                  aria-expanded={helpersOpen}
                  onClick={() => toggle(helperKey)}
                >
                  <span className="cb-caret">{helpersOpen ? '▾' : '▸'}</span>
                  <span>内部方法</span>
                  <span className="cb-group-count">{helperMethods.length}</span>
                </button>
                {helpersOpen && (
                  <div className="cb-helpers-body">
                    {helperMethods.map((item) => renderMethodRow(item))}
                  </div>
                )}
              </div>
            )}

            {childItems.length === 0 && interfaces.length === 0 && (
              <div className="ov-none">无公开方法</div>
            )}
          </div>
        )}
      </div>
    );
  }

  // ── 归属分组（数据体 / 数据库表等）──
  const showSub = Boolean(group.sub && group.sub !== group.file);
  const kindBadge = group.by !== 'owner' ? unitKindLabel(group.unitKind) : undefined;
  const groupTitle = group.file
    ? (showSub ? `${group.file} —— ${group.sub}` : group.file)
    : (group.sub ? `${group.label} —— ${group.sub}` : group.label);

  return (
    <div className="cb-group">
      <button
        type="button"
        className="cb-group-head"
        aria-expanded={isOpen}
        onClick={() => toggle(group.id)}
        title={groupTitle}
      >
        <span className="cb-caret">{isOpen ? '▾' : '▸'}</span>
        <span className="cb-group-name">{group.label}</span>
        {kindBadge && <span className={`cb-group-kind kind-${group.unitKind}`}>{kindBadge}</span>}
        {showSub && <span className="cb-group-sub">{group.sub}</span>}
        <span className="cb-group-count">{group.items.length}</span>
      </button>

      {isOpen && (
        <div className="cb-group-body">
          {group.items.length === 0 && <div className="ov-none">这一组没有内容</div>}
          {group.items.map((item) => renderMethodRow(item))}
        </div>
      )}
    </div>
  );
}

/**
 * ★ 一个树节点行 —— 点它 → 右侧显示关联。
 */
function ItemRow({
  item,
  selected,
  revealed,
  onSelect,
}: {
  item: TreeItem;
  selected: boolean;
  /** ★ 被双击定位到 —— 临时高亮（比 selected 更醒目） */
  revealed: boolean;
  onSelect: () => void;
}): React.ReactElement {
  return (
    <button
      type="button"
      // ★ data-node-id —— 双击画布后要靠它定位到这个节点
      data-node-id={item.id}
      className={`cb-item ${selected ? 'selected' : ''} ${revealed ? 'revealed' : ''} cat-${
        item.category
      } ${item.kind === 'method' ? 'cb-item-method' : ''} ${
        // ★★★ v32：**类项** —— 一个类一个框（UML 的本体）
        item.kind === 'unit' ? 'cb-item-class' : ''
      } ${
        // ★★★ v26：辅助方法 —— 淡显，和核心方法区分开
        item.helper ? 'cb-item-helper' : ''
      }`}
      onClick={onSelect}
      title={
        item.kind === 'method'
          ? `${item.sub ?? item.label}  —— 属于 ${item.file ?? item.unitId ?? ''}${
              // ★ 辅助方法额外说明 —— 让用户知道点它会看到什么
              item.helper ? '（辅助方法 · 点击显示核心方法的链路）' : ''
            }`
          : item.kind === 'unit' && item.file
            ? (item.sub && item.sub !== item.file ? `${item.file} —— ${item.sub}` : item.file)
            : item.handler
              ? `${item.sub ?? item.label}  →  ${item.handler}()`
              : (item.sub ?? item.label)
      }
    >
      <span className="cb-item-label">
        {item.kind === 'method' && <span className="cb-sym-icon is-method">ƒ</span>}
        {item.label}
      </span>
      {item.kind === 'table' && <span className="cb-item-tag">表</span>}
      {/* ★★★ v32：**类项标记** —— 告诉用户「点它看类级视图」（前端节点直接显示细粒度子类型）。 */}
      {item.kind === 'unit' && (
        <span className="cb-item-tag cb-item-tag-class">
          {unitKindLabel(item.unitKind) ?? '类'}
        </span>
      )}
      {item.mapsToTable && <span className="cb-item-tag">→ {item.mapsToTable}</span>}
      {/* ★★★ 入口项 —— 显示承载它的方法名。
          ★ 一个 Controller 里有多个接口方法，光看路由串不知道是哪个方法。 */}
      {item.kind === 'entry' && item.handler && (
        <span className="cb-item-handler">{item.handler}()</span>
      )}
      {item.kind === 'entry' && item.sub && (
        <span className="cb-item-path">{item.sub}</span>
      )}
      {/* ★★★ v7：方法项 —— 显示参数与返回类型（UML 方法框的形态）
          ★ label 已经是 `list()`，这里补 `RoleQuery` 和返回类型。 */}
      {item.kind === 'method' && item.signature && (
        <span className="cb-item-signature">{item.signature}</span>
      )}
      {item.kind === 'method' && item.returns && (
        <span className="cb-item-returns">→ {item.returns}</span>
      )}
      {/* ★★★ v26：辅助方法 —— 加个「内部」标记 */}
      {item.helper && <span className="cb-item-tag">内部</span>}
    </button>
  );
}

/** 一级分组（扫描问题等）。 */
function Group({
  onVisit, active,
  id,
  label,
  count,
  open,
  toggle,
  children,
}: {
  id: string;
  label: string;
  count: number;
  open: Set<string>;
  toggle: (id: string) => void;
  children: React.ReactNode;
  onVisit?: () => void;
  active?: boolean;
}): React.ReactElement {
  const isOpen = open.has(id);
  return (
    <div className="cb-branch">
      <div className="mx-tree-line">
      {onVisit && <button className="mx-tree-toggle" aria-expanded={isOpen} aria-label={(isOpen ? '收起' : '展开') + label}
        onClick={() => toggle(id)}>{isOpen ? '▾' : '▸'}</button>}
      <button
        type="button"
        className={'cb-branch-head' + (active ? ' selected' : '')}
        aria-expanded={onVisit ? undefined : isOpen}
        onClick={onVisit ?? (() => toggle(id))}
      >
        {!onVisit && <span className="cb-caret">{isOpen ? '▾' : '▸'}</span>}
        <span className="cb-branch-label">{label}</span>
        <span className="cb-branch-count">{count}</span>
      </button>
      </div>
      {isOpen && <div className="cb-branch-body">{children}</div>}
    </div>
  );
}

// ══════════════════════════════════════════════════════════
// 辅助
// ══════════════════════════════════════════════════════════

/** 技术栈显示名。 */
function stackName(stack: string): string {
  const map: Record<string, string> = {
    java: 'Java',
    python: 'Python',
    vue: 'Vue',
    react: 'React',
    angular: 'Angular',
    svelte: 'Svelte',
    next: 'Next.js',
    nuxt: 'Nuxt',
    go: 'Go',
    node: 'Node.js',
  };
  return map[stack] ?? stack;
}

/**
 * ★ 转义 CSS 选择器里的特殊字符。
 *
 *   节点 id 里带 `:`（`table:agent_conversations`）、`/`、空格 ——
 *   直接拼进属性选择器会选不中，甚至让选择器语法出错。
 *
 *   优先用原生 `CSS.escape`（浏览器全都支持），
 *   拿不到时退回一个保守的手写实现。
 */
export function cssEscape(value: string): string {
  const native = (globalThis as { CSS?: { escape?: (v: string) => string } }).CSS?.escape;
  if (typeof native === 'function') return native(value);

  // ★ 兜底 —— 只转义在属性选择器里真正有危险的字符
  return value.replace(/["'\\\]\[]/g, '\\$&').replace(/:/g, '\\:');
}

