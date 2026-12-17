import { useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import type { AcpAgentConfig, ConfigOption } from '@/api/acp';

export interface FlatOption {
  value: string;
  name: string;
}

export interface CollabModeOption {
  key: string; // '$mode' or configOption.id
  label: string;
  currentValue: string;
  options: FlatOption[];
}

export interface ClassifiedOptions {
  modelOption?: ConfigOption;
  effortOption?: ConfigOption;
  speedOption?: ConfigOption;
  collabMode?: CollabModeOption;
  extraOptions: ConfigOption[];
}

export function flattenConfigOptions(opt?: ConfigOption): FlatOption[] {
  if (!opt?.options) return [];
  return opt.options.flatMap((v) => v.options ?? [v]);
}

const EFFORT_RE = /(?:^|[_-])(effort|thought|thinking|reasoning)(?:$|[_-])/i;
const SPEED_RE = /(?:^|[_-])(speed|fast)(?:$|[_-])/i;
const COLLAB_MODE_RE = /^(mode|collaboration[_-]?mode|work[_-]?mode|agent[_-]?mode)$/i;
const PERMISSION_DUP_RE = /(approval|permission|sandbox|auto[_-]?approve)/i;

export function classifyConfigOptions(
  options: ConfigOption[],
  modes?: { currentModeId: string; availableModes: { id: string; name: string }[] },
  currentModeOverride?: string,
): ClassifiedOptions {
  let modelOption: ConfigOption | undefined;
  let effortOption: ConfigOption | undefined;
  let speedOption: ConfigOption | undefined;
  let modeConfigOption: ConfigOption | undefined;
  const extraOptions: ConfigOption[] = [];

  for (const o of options) {
    if (o.id === 'model' && o.options) {
      modelOption = o;
      continue;
    }
    if (!effortOption && (EFFORT_RE.test(o.id) || EFFORT_RE.test(o.name))) {
      effortOption = o;
      continue;
    }
    if (!speedOption && (SPEED_RE.test(o.id) || SPEED_RE.test(o.name))) {
      speedOption = o;
      continue;
    }
    if (!modeConfigOption && COLLAB_MODE_RE.test(o.id) && o.options) {
      modeConfigOption = o;
      continue;
    }
    if (PERMISSION_DUP_RE.test(o.id) || PERMISSION_DUP_RE.test(o.name)) {
      continue;
    }
    if (COLLAB_MODE_RE.test(o.id)) {
      continue;
    }
    extraOptions.push(o);
  }

  let collabMode: CollabModeOption | undefined;
  if (modeConfigOption) {
    collabMode = {
      key: modeConfigOption.id,
      label: '协作模式',
      currentValue: String(modeConfigOption.currentValue),
      options: flattenConfigOptions(modeConfigOption),
    };
  } else if (modes && modes.availableModes.length > 0) {
    collabMode = {
      key: '$mode',
      label: '协作模式',
      currentValue: currentModeOverride ?? modes.currentModeId,
      options: modes.availableModes.map((m) => ({ value: m.id, name: m.name })),
    };
  }

  return { modelOption, effortOption, speedOption, collabMode, extraOptions };
}

interface AgentPickerProps {
  agents: AcpAgentConfig[];
  selectedAgentId: string;
  disabled: boolean;
  onSelect: (agentId: string) => void;
  onOpenManage: () => void;
}

export function AgentPicker({
  agents,
  selectedAgentId,
  disabled,
  onSelect,
  onOpenManage,
}: AgentPickerProps): React.ReactElement {
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, [open]);

  if (agents.length === 0) {
    return (
      <button type="button" className="btn sm primary" onClick={onOpenManage}>
        + 配置 Agent
      </button>
    );
  }

  const current = agents.find((a) => a.id === selectedAgentId) ?? agents[0];

  return (
    <div className="agent-picker-wrap" ref={wrapRef}>
      <button
        type="button"
        className={`agent-picker-btn ${open ? 'active' : ''}`}
        disabled={disabled}
        title={`当前 Agent：${current.name}`}
        onClick={() => setOpen((v) => !v)}
      >
        <span className="agent-picker-label">{current.name}</span>
        <span className="agent-picker-caret">▾</span>
      </button>

      {open && (
        <div className="agent-picker-popover is-agent" role="menu" aria-label="选择已登录 Agent">
          <div className="agent-picker-head">已登录 Agent</div>
          <div className="agent-picker-list">
            {agents.map((a) => {
              const active = a.id === current.id;
              return (
                <button
                  key={a.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={active}
                  className={`agent-picker-item ${active ? 'is-active' : ''}`}
                  onClick={() => {
                    onSelect(a.id);
                    setOpen(false);
                  }}
                >
                  <span className="agent-picker-item-name">{a.name}</span>
                  {active && <span className="agent-picker-check">✓</span>}
                </button>
              );
            })}
          </div>
          <div className="agent-picker-divider" />
          <button
            type="button"
            className="agent-picker-manage"
            onClick={() => {
              setOpen(false);
              onOpenManage();
            }}
          >
            <span>⚙ 管理 / 添加更多 Agent…</span>
          </button>
        </div>
      )}
    </div>
  );
}

interface ModelPickerProps {
  modelOption?: ConfigOption;
  effortOption?: ConfigOption;
  speedOption?: ConfigOption;
  currentModelValue: string;
  disabled: boolean;
  onSelectModel: (modelValue: string, effortValue?: string) => void;
  onSelectEffort: (effortId: string, value: string | boolean) => void;
  onSelectSpeed: (speedId: string, value: string | boolean) => void;
}

export function ModelPicker({
  modelOption,
  effortOption,
  speedOption,
  currentModelValue,
  disabled,
  onSelectModel,
  onSelectEffort,
  onSelectSpeed,
}: ModelPickerProps): React.ReactElement | null {
  const [open, setOpen] = useState(false);
  const [hoveredModel, setHoveredModel] = useState<string | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, [open]);

  const models = useMemo(() => flattenConfigOptions(modelOption), [modelOption]);
  const efforts = useMemo(() => flattenConfigOptions(effortOption), [effortOption]);
  const speeds = useMemo(() => flattenConfigOptions(speedOption), [speedOption]);

  if (!modelOption || models.length === 0) return null;

  const currentModelObj =
    models.find((m) => m.value === currentModelValue) ??
    models.find((m) => m.value === String(modelOption.currentValue)) ??
    models[0];

  const currentEffortValue = effortOption ? String(effortOption.currentValue) : '';
  const currentEffortObj = efforts.find((e) => e.value === currentEffortValue);

  return (
    <div className="agent-picker-wrap" ref={wrapRef}>
      <button
        type="button"
        className={`agent-picker-btn is-model ${open ? 'active' : ''}`}
        disabled={disabled}
        title={
          currentEffortObj
            ? `${currentModelObj.name} · 思考深度: ${currentEffortObj.name}`
            : currentModelObj.name
        }
        onClick={() => {
          setHoveredModel(currentModelObj.value);
          setOpen((v) => !v);
        }}
      >
        <span className="agent-picker-label">{currentModelObj.name}</span>
        {currentEffortObj && (
          <span className="agent-picker-effort-tag">{currentEffortObj.name}</span>
        )}
        <span className="agent-picker-caret">▾</span>
      </button>

      {open && (
        <div className="agent-picker-popover is-model" role="menu" aria-label="选择模型与思考深度">
          <div className="agent-picker-head">
            <span>模型</span>
            {efforts.length > 0 && <span className="agent-picker-head-sub">悬浮选思考深度</span>}
          </div>
          <div className="agent-picker-list">
            {models.map((m) => {
              const active = m.value === currentModelObj.value;
              const expanded = hoveredModel === m.value || (hoveredModel === null && active);
              return (
                <div
                  key={m.value}
                  className={`agent-model-row ${active ? 'is-active' : ''}`}
                  onMouseEnter={() => setHoveredModel(m.value)}
                >
                  <button
                    type="button"
                    role="menuitemradio"
                    aria-checked={active}
                    className="agent-model-main"
                    onClick={() => {
                      onSelectModel(m.value);
                      setOpen(false);
                    }}
                  >
                    <span className="agent-picker-item-name">{m.name}</span>
                    {active && <span className="agent-picker-check">✓</span>}
                  </button>
                  {efforts.length > 0 && expanded && (
                    <div className="agent-effort-strip" role="group" aria-label="思考深度">
                      {efforts.map((ef) => {
                        const efActive = active && ef.value === currentEffortValue;
                        return (
                          <button
                            key={ef.value}
                            type="button"
                            className={`agent-effort-pill ${efActive ? 'is-active' : ''}`}
                            onClick={(e) => {
                              e.stopPropagation();
                              if (active && effortOption) {
                                onSelectEffort(effortOption.id, ef.value);
                              } else {
                                onSelectModel(m.value, ef.value);
                              }
                              setOpen(false);
                            }}
                          >
                            {ef.name}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          {effortOption && !efforts.length && typeof effortOption.currentValue === 'boolean' && (
            <>
              <div className="agent-picker-divider" />
              <label className="agent-picker-toggle">
                <span>{effortOption.name}</span>
                <input
                  type="checkbox"
                  checked={effortOption.currentValue}
                  onChange={(e) => onSelectEffort(effortOption.id, e.target.checked)}
                />
              </label>
            </>
          )}

          {speedOption && (
            <>
              <div className="agent-picker-divider" />
              {speeds.length > 0 ? (
                <div className="agent-picker-speed">
                  <span className="agent-picker-speed-label">{speedOption.name}</span>
                  <div className="agent-effort-strip">
                    {speeds.map((sp) => {
                      const spActive = String(speedOption.currentValue) === sp.value;
                      return (
                        <button
                          key={sp.value}
                          type="button"
                          className={`agent-effort-pill ${spActive ? 'is-active' : ''}`}
                          onClick={() => onSelectSpeed(speedOption.id, sp.value)}
                        >
                          {sp.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : typeof speedOption.currentValue === 'boolean' ? (
                <label className="agent-picker-toggle">
                  <span>{speedOption.name}</span>
                  <input
                    type="checkbox"
                    checked={speedOption.currentValue}
                    onChange={(e) => onSelectSpeed(speedOption.id, e.target.checked)}
                  />
                </label>
              ) : null}
            </>
          )}
        </div>
      )}
    </div>
  );
}
