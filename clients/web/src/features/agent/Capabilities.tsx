import { useEffect, useState } from 'react';
import { requestJson, type AcpAgentConfig } from '@/api/acp';

type Entry = { name: string; enabled: boolean; agents: string[] };
type Skill = Entry & { content: string };
type Server = Entry & {
  transport: 'stdio' | 'http';
  command: string;
  args: string[];
  env: Record<string, string>;
};
export type Catalog = { revision: number; servers: Server[]; skills: Skill[] };
const endpoint = '/api/acp/capabilities';
export const fetchCatalog = () => requestJson<Catalog>(endpoint);

type Props = {
  section: 'mcp' | 'skills' | 'tools';
  agents: AcpAgentConfig[];
  onChanged?: () => void;
};

export function Capabilities({ section, agents, onChanged }: Props) {
  const [config, setConfig] = useState<Catalog>({ revision: 0, servers: [], skills: [] });
  const [draft, setDraft] = useState<Server | Skill | null>(null);
  const [editing, setEditing] = useState('');
  const [error, setError] = useState('');
  const [pending, setPending] = useState(false);
  const [tools, setTools] = useState<Record<string, string[]>>({});
  const skill = section === 'skills';
  const entries = skill ? config.skills : config.servers;
  useEffect(() => {
    void fetchCatalog()
      .then(setConfig)
      .catch((e) => setError(e.message));
  }, []);
  function edit(item?: Server | Skill) {
    setError('');
    setEditing(item?.name ?? '');
    const base = { name: '', enabled: true, agents: [] };
    setDraft(
      item ??
        (skill
          ? { ...base, content: '' }
          : { ...base, transport: 'stdio', command: '', args: [], env: {} }),
    );
  }
  async function save(name: string, item?: Server | Skill) {
    setPending(true);
    setError('');
    try {
      const next = entries.filter((x) => x.name !== name);
      const updated = await requestJson<Catalog>(endpoint, {
        method: 'PUT',
        body: JSON.stringify({
          ...config,
          [skill ? 'skills' : 'servers']: item ? [...next, item] : next,
        }),
      });
      setConfig(updated);
      setDraft(null);
      setTools({});
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setPending(false);
    }
  }
  async function test(name: string) {
    setPending(true);
    setError('');
    try {
      const result = await requestJson<{ tools: string[] }>(
        `/api/acp/mcp/${encodeURIComponent(name)}/test`,
        { method: 'POST', body: '{}' },
      );
      setTools((prev) => ({ ...prev, [name]: result.tools }));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setPending(false);
    }
  }
  return (
    <section className="cap-editor">
      <div className="acp-discover-head">
        <strong>{skill ? '公共 Skills' : section === 'tools' ? '工具与权限' : '公共 MCP'}</strong>
        {section !== 'tools' && (
          <button className="btn sm" disabled={pending} onClick={() => edit()}>
            ＋ {skill ? '新建技能' : '添加服务'}
          </button>
        )}
      </div>
      <p className="acp-modal-sub">
        {skill
          ? '导入 SKILL.md 或编写说明。选中后发送给 Agent，不自动运行脚本。'
          : section === 'tools'
            ? '内置 Codial MCP 随会话加载。原生工具调用和审批在对话中展示。测试仅查询工具列表，直接注入的 MCP 由 Agent 管理执行权限。'
            : '全局配置，在新会话生效。测试和注入会启动本机程序或连接远端，请只添加可信服务。'}
      </p>
      {error && (
        <div role="alert" className="error-box">
          {error}
        </div>
      )}
      {draft && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void save(editing, draft);
          }}
        >
          <label>
            名称
            <input
              required
              pattern="[a-zA-Z0-9_\-]{1,64}"
              value={draft.name}
              onChange={(e) => setDraft({ ...draft, name: e.target.value })}
            />
          </label>
          {'content' in draft ? (
            <>
              <label>
                导入 SKILL.md
                <input
                  type="file"
                  accept=".md"
                  onChange={async (e) => {
                    const file = e.target.files?.[0];
                    if (!file) return;
                    if (file.size > 131072) {
                      setError('文件超过 128 KiB');
                      return;
                    }
                    const content = await file.text();
                    const name = content.match(/^name:\s*["']?([\w-]+)/m)?.[1] ?? draft.name;
                    setDraft({ ...draft, name, content });
                  }}
                />
              </label>
              <label>
                技能说明
                <textarea
                  rows={9}
                  required
                  value={draft.content}
                  onChange={(e) => setDraft({ ...draft, content: e.target.value })}
                />
              </label>
            </>
          ) : (
            <>
              <label>
                传输方式
                <select
                  value={draft.transport}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      transport: e.target.value as Server['transport'],
                      command: '',
                      args: [],
                      env: {},
                    })
                  }
                >
                  <option value="stdio">本机 stdio</option>
                  <option value="http">Streamable HTTP</option>
                </select>
              </label>
              <label>
                {draft.transport === 'http' ? '服务 URL' : '启动程序（建议绝对路径）'}
                <input
                  required
                  value={draft.command}
                  onChange={(e) => setDraft({ ...draft, command: e.target.value })}
                />
              </label>
              {draft.transport === 'stdio' && (
                <>
                  <label>
                    参数，每行一个
                    <textarea
                      rows={3}
                      value={draft.args.join('\n')}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          args: e.target.value ? e.target.value.split('\n') : [],
                        })
                      }
                    />
                  </label>
                  <label>
                    继承服务端环境变量（逗号分隔，仅填变量名）
                    <input
                      defaultValue={Object.keys(draft.env).join(',')}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          env: Object.fromEntries(
                            e.target.value
                              .split(',')
                              .map((x) => x.trim())
                              .filter(Boolean)
                              .map((x) => [x, x]),
                          ),
                        })
                      }
                    />
                  </label>
                </>
              )}
            </>
          )}
          <div>适用 Agent（不勾选表示全部）</div>
          <div className="cap-actions">
            {agents.map((a) => (
              <label key={a.id}>
                <input
                  type="checkbox"
                  checked={draft.agents.includes(a.id)}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      agents: e.target.checked
                        ? [...draft.agents, a.id]
                        : draft.agents.filter((id) => id !== a.id),
                    })
                  }
                />
                {a.name}
              </label>
            ))}
          </div>
          <div className="cap-actions">
            <button
              type="submit"
              className="btn sm primary"
              disabled={pending || entries.some((i) => i.name === draft.name && i.name !== editing)}
            >
              保存
            </button>
            <button type="button" className="btn sm" onClick={() => setDraft(null)}>
              取消
            </button>
          </div>
        </form>
      )}
      {!entries.length && !draft && <small>暂无{skill ? '公共技能' : '公共 MCP 服务'}</small>}
      {entries.map((item) => (
        <div className="acp-discover-card" key={item.name}>
          <strong>
            {item.name} · {item.enabled ? '已启用' : '已停用'}
          </strong>
          <small>{item.agents.join(' · ') || '全部 Agent'}</small>
          <div className="cap-actions">
            {!skill && (
              <button disabled={pending} className="btn sm" onClick={() => void test(item.name)}>
                测试并列出工具
              </button>
            )}
            {section !== 'tools' && (
              <>
                <button disabled={pending || !!draft} className="btn sm" onClick={() => edit(item)}>
                  编辑
                </button>
                <button
                  disabled={pending || !!draft}
                  className="btn sm"
                  onClick={() => void save(item.name, { ...item, enabled: !item.enabled })}
                >
                  {item.enabled ? '停用' : '启用'}
                </button>
                <button
                  disabled={pending || !!draft}
                  className="btn sm"
                  onClick={() => {
                    if (window.confirm('移除 ' + item.name + '？')) void save(item.name);
                  }}
                >
                  删除
                </button>
              </>
            )}
          </div>
          {Object.hasOwn(tools, item.name) && (
            <small>
              已发现 {tools[item.name].length} 个工具 · {tools[item.name].join(' · ')}
            </small>
          )}
        </div>
      ))}
      {pending && <progress aria-label="处理中" />}
    </section>
  );
}
