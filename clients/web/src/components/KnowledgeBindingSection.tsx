import { useCallback, useEffect, useState } from 'react';
import type React from 'react';
import { api } from '../api/client';
import type { AnnotationStatus, TargetContextResult } from '../api/types';

const STATUS_OPTIONS: { value: AnnotationStatus; label: string }[] = [
  { value: 'todo', label: '待开始' },
  { value: 'analyzing', label: '分析中' },
  { value: 'developing', label: '开发中' },
  { value: 'verifying', label: '验证中' },
  { value: 'done', label: '已完成' },
];

export type BindingTargetKind = 'unit' | 'module' | 'chain' | 'method';

export function KnowledgeBindingSection({
  unitId,
  targetKind = 'unit',
  targetId,
}: {
  unitId?: string;
  targetKind?: BindingTargetKind;
  targetId?: string;
}): React.ReactElement {
  const effectiveId = targetId ?? unitId ?? '';
  const [ctx, setCtx] = useState<TargetContextResult | null>(null);
  const [goal, setGoal] = useState('');
  const [status, setStatus] = useState<AnnotationStatus>('todo');
  const [saving, setSaving] = useState(false);
  const [newDocTitle, setNewDocTitle] = useState('');
  const [newSkillId, setNewSkillId] = useState('');
  const [msg, setMsg] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!effectiveId) {
      setCtx(null);
      return;
    }
    try {
      const res = await api.targetContext(targetKind, effectiveId);
      setCtx(res);
      const own = res.annotations.find(
        (a) => a.target.kind === targetKind && a.target.id === effectiveId,
      );
      setGoal(own?.goal ?? '');
      setStatus(own?.status ?? 'todo');
    } catch {
      setCtx(null);
    }
  }, [targetKind, effectiveId]);

  useEffect(() => {
    void load();
  }, [load]);

  const saveMeta = async () => {
    setSaving(true);
    setMsg(null);
    try {
      const own = ctx?.annotations.find(
        (a) => a.target.kind === targetKind && a.target.id === effectiveId,
      );
      await api.upsertAnnotation({
        ...(own ?? { target: { kind: targetKind, id: effectiveId } }),
        goal: goal.trim() || undefined,
        status,
      });
      await load();
      setMsg('已保存目标与状态');
    } catch (e) {
      setMsg((e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  const handleCreateDoc = async () => {
    const title = newDocTitle.trim();
    if (!title) return;
    setSaving(true);
    setMsg(null);
    try {
      const res = await api.createAnnotationDoc({
        target: { kind: targetKind, id: effectiveId },
        title,
        kind: 'design',
      });
      setNewDocTitle('');
      await load();
      setMsg(`已创建文档：${res.filePath}`);
    } catch (e) {
      setMsg((e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  const handleCreateSkill = async () => {
    const id = newSkillId.trim();
    if (!id) return;
    setSaving(true);
    setMsg(null);
    try {
      const res = await api.createAnnotationSkill({
        target: { kind: targetKind, id: effectiveId },
        id,
      });
      setNewSkillId('');
      await load();
      setMsg(`已创建 Skill：${res.filePath}`);
    } catch (e) {
      setMsg((e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="udp-section">
      <div className="udp-section-title">研发目标与知识绑定（文档 / Skill）</div>

      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginBottom: 8 }}>
        <select
          className="udp-role-select"
          value={status}
          disabled={saving}
          onChange={(e) => setStatus(e.target.value as AnnotationStatus)}
        >
          {STATUS_OPTIONS.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
        <input
          type="text"
          value={goal}
          disabled={saving}
          placeholder="当前阶段目标（如：补齐幂等校验）"
          onChange={(e) => setGoal(e.target.value)}
          style={{ flex: 1, minWidth: 160, padding: '4px 8px', fontSize: 12 }}
        />
        <button type="button" className="btn sm primary" disabled={saving} onClick={() => void saveMeta()}>
          保存
        </button>
      </div>

      {Boolean(ctx?.docs.length) && (
        <div style={{ fontSize: 12, marginBottom: 6 }}>
          <strong>关联文档：</strong>
          {ctx!.docs.map((d, i) => (
            <span key={`${d.pathOrUrl}-${i}`} style={{ marginRight: 8 }}>
              📄 {d.title} (<code>{d.pathOrUrl}</code>)
            </span>
          ))}
        </div>
      )}

      {Boolean(ctx?.skills.length) && (
        <div style={{ fontSize: 12, marginBottom: 6 }}>
          <strong>专属 Skill：</strong>
          {ctx!.skills.map((s) => (
            <span key={s.id} style={{ marginRight: 8 }}>
              ⚡ {s.id} (<code>{s.path}</code>)
            </span>
          ))}
        </div>
      )}

      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 6 }}>
        <input
          type="text"
          value={newDocTitle}
          disabled={saving}
          placeholder="新文档标题…"
          onChange={(e) => setNewDocTitle(e.target.value)}
          style={{ flex: 1, minWidth: 120, padding: '4px 8px', fontSize: 12 }}
        />
        <button
          type="button"
          className="btn sm"
          disabled={saving || !newDocTitle.trim()}
          onClick={() => void handleCreateDoc()}
        >
          + 创建文档
        </button>
        <input
          type="text"
          value={newSkillId}
          disabled={saving}
          placeholder="新 Skill id（如 auth-rule）"
          onChange={(e) => setNewSkillId(e.target.value)}
          style={{ flex: 1, minWidth: 130, padding: '4px 8px', fontSize: 12 }}
        />
        <button
          type="button"
          className="btn sm"
          disabled={saving || !newSkillId.trim()}
          onClick={() => void handleCreateSkill()}
        >
          + 创建 Skill
        </button>
      </div>

      {msg && <div style={{ fontSize: 11, marginTop: 6, opacity: 0.8 }}>{msg}</div>}
    </section>
  );
}
