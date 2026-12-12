import { useEffect, useState } from 'react';
import type React from 'react';
import { api } from '../api/client';
import type { FunctionalChain, FunctionalChainUnit, ModuleOverview } from '../api/types';

export interface ModuleOverviewPanelProps {
  moduleId: string;
  onSelectChain: (chain: FunctionalChain) => void;
  onSelectUnit: (unitId: string, label?: string) => void;
}

const ROLE_META: {
  key: 'entry' | 'function' | 'foundation' | 'data' | 'support';
  label: string;
}[] = [
  { key: 'entry', label: '入口层' },
  { key: 'function', label: '功能层' },
  { key: 'foundation', label: '基础层' },
  { key: 'data', label: '数据体' },
  { key: 'support', label: '支撑层' },
];

export function ModuleOverviewPanel({
  moduleId,
  onSelectChain,
  onSelectUnit,
}: ModuleOverviewPanelProps): React.ReactElement {
  const [overview, setOverview] = useState<ModuleOverview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .moduleOverview(moduleId)
      .then((res) => {
        if (!cancelled) setOverview(res);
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
  }, [moduleId]);

  if (loading && !overview) {
    return <div className="empty">正在聚合业务模块视图…</div>;
  }
  if (error) {
    return <div className="error-bar">{error}</div>;
  }
  if (!overview) {
    return <div className="empty">暂无业务模块数据</div>;
  }

  return (
    <div className="mo-root">
      {/* 汇总指标条 */}
      <div className="mo-stats">
        <span>{overview.functionalChains.length} 条功能链路</span>
        <span>{overview.lanes.length} 个参与工程</span>
        <span>{overview.tables.length} 张数据表</span>
        {overview.crossProjectLinks.length > 0 && (
          <span>{overview.crossProjectLinks.length} 条跨端关联</span>
        )}
        {overview.purpose && <span className="mo-purpose">{overview.purpose}</span>}
      </div>

      {/* 横向：工程泳道（每个工程内纵向展示功能链路 + 五类角色类清单） */}
      <div className="mo-lanes">
        {overview.lanes.map((lane) => (
          <section key={lane.projectId} className="mo-lane">
            <header className="mo-lane-head">
              <strong>{lane.projectId}</strong>
              <span className="cb-root-stack">{lane.stack}</span>
              <span className="cb-root-stats">
                {lane.functionalChains.length} 功能链
              </span>
            </header>

            <div className="mo-lane-body">
              {/* 纵向功能链路 */}
              <div className="mo-section">
                <div className="mo-section-title">功能链路（点击查看完整调用画布）</div>
                {!lane.functionalChains.length ? (
                  <div className="ov-none">该工程下暂无归属功能链路</div>
                ) : (
                  <div className="mo-chains">
                    {lane.functionalChains.map((fc) => (
                      <button
                        key={fc.id}
                        type="button"
                        className="mo-chain-card"
                        onClick={() => onSelectChain(fc)}
                        title={`点击查看 ${fc.label} 的多入口→功能→基础/表完整链路`}
                      >
                        <div className="mo-chain-top">
                          <span className="mo-chain-name">{fc.label}</span>
                          <span className="cb-branch-count">
                            {fc.entries.length} 入口
                          </span>
                        </div>
                        <div className="mo-chain-meta">
                          {fc.entries.length > 0 && (
                            <span>
                              入口: {fc.entries.slice(0, 2).map((e) => e.label).join('、')}
                              {fc.entries.length > 2 ? ` 等${fc.entries.length}个` : ''}
                            </span>
                          )}
                          {fc.foundations.length > 0 && (
                            <span>基础: {fc.foundations.length}</span>
                          )}
                          {fc.tables.length > 0 && <span>表: {fc.tables.length}</span>}
                          {fc.dataUnits.length > 0 && (
                            <span>数据: {fc.dataUnits.length}</span>
                          )}
                        </div>
                      </button>
                    ))}
                  </div>
                )}
              </div>

              {/* 角色类分布 */}
              <div className="mo-section">
                <div className="mo-section-title">涉及类（按分层角色）</div>
                <div className="mo-roles">
                  {ROLE_META.map(({ key, label }) => {
                    const list: FunctionalChainUnit[] = lane.roles[key];
                    if (!list.length) return null;
                    return (
                      <div key={key} className="mo-role-group">
                        <div className="mo-role-label">
                          {label} ({list.length})
                        </div>
                        <div className="mo-role-chips">
                          {list.map((u) => (
                            <button
                              key={u.unitId}
                              type="button"
                              className="mo-unit-chip"
                              title={u.file}
                              onClick={() => onSelectUnit(u.unitId, u.label)}
                            >
                              {u.label}
                            </button>
                          ))}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </section>
        ))}

        {/* 数据库泳道 */}
        {overview.tables.length > 0 && (
          <section className="mo-lane mo-lane-db">
            <header className="mo-lane-head">
              <strong>数据库表</strong>
              <span className="cb-root-stack">DB</span>
              <span className="cb-root-stats">{overview.tables.length} 张</span>
            </header>
            <div className="mo-lane-body">
              <div className="mo-role-chips">
                {overview.tables.map((t) => (
                  <button
                    key={t}
                    type="button"
                    className="mo-unit-chip mo-table-chip"
                    onClick={() => onSelectUnit(`table:${t}`, t)}
                  >
                    {t}
                  </button>
                ))}
              </div>
            </div>
          </section>
        )}
      </div>

      {/* 跨端关联 */}
      {overview.crossProjectLinks.length > 0 && (
        <div className="mo-cross">
          <div className="mo-section-title">跨工程关联</div>
          <div className="mo-cross-list">
            {overview.crossProjectLinks.map((lk, idx) => (
              <div key={idx} className="mo-cross-item">
                <span>
                  [{lk.fromProject}] {lk.fromLabel}
                </span>
                <span className="mo-cross-arrow">→</span>
                <span>
                  [{lk.toProject}] {lk.toLabel}
                </span>
                {lk.via && <span className="mo-cross-via">{lk.via}</span>}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
