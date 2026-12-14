import { execFile } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { afterAll, describe, expect, it } from 'vitest';
import { createCodial } from '../src/kernel/codial.js';
import { createMcpServer } from '../src/expose/mcp/index.js';

const execFileAsync = promisify(execFile);

describe('操作审计日志与按批次回撤（activity.jsonl + GitAnchor）', async () => {
  const tmpRoot = await fs.mkdtemp(path.join(os.tmpdir(), 'codial-activity-'));
  const prevHome = process.env.CODIAL_HOME;
  process.env.CODIAL_HOME = path.join(tmpRoot, 'home');

  const projectDir = path.join(tmpRoot, 'backend');
  await fs.mkdir(path.join(projectDir, 'src'), { recursive: true });
  await fs.writeFile(
    path.join(projectDir, 'src', 'Helper.java'),
    'public class Helper {\n  public static String ping() { return "pong"; }\n}\n',
    'utf8',
  );

  // 初始化 Git 仓库以验证 GitAnchor 采集
  await execFileAsync('git', ['init'], { cwd: projectDir }).catch(() => {});
  await execFileAsync('git', ['config', 'user.email', 'test@example.com'], { cwd: projectDir }).catch(() => {});
  await execFileAsync('git', ['config', 'user.name', 'Test'], { cwd: projectDir }).catch(() => {});
  await execFileAsync('git', ['add', '.'], { cwd: projectDir }).catch(() => {});
  await execFileAsync('git', ['commit', '-m', 'init'], { cwd: projectDir }).catch(() => {});

  const workspaceDir = path.join(tmpRoot, 'ws');
  await fs.mkdir(path.join(workspaceDir, 'codial'), { recursive: true });
  await fs.writeFile(
    path.join(workspaceDir, 'codial', 'workspace.json'),
    JSON.stringify(
      {
        version: 1,
        name: 'activity-ws',
        projects: [
          { id: 'backend', name: '后端', path: '../backend', scan: { stacks: ['java'], roots: [] } },
        ],
        databases: [],
        modules: [],
        standards: [],
        staleDays: 14,
      },
      null,
      2,
    ),
    'utf8',
  );

  afterAll(async () => {
    if (prevHome === undefined) delete process.env.CODIAL_HOME;
    else process.env.CODIAL_HOME = prevHome;
    await fs.rm(tmpRoot, { recursive: true, force: true });
  });

  it('Agent 分类记录会写入 activity.jsonl（含 GitAnchor），回撤后即时恢复 facts.json', async () => {
    const codial = createCodial(workspaceDir);
    const factsBefore = await codial.scan({}, { actor: 'human', channel: 'cli' });
    const unit = factsBefore.units.find((u) => u.fqn.endsWith('Helper'));
    expect(unit).toBeDefined();
    const originalRole = unit!.role;

    // 1. Agent 提交二次分类
    const applyRes = await codial.applyClassificationDecisions(
      [
        {
          target: { unitId: unit!.id },
          role: { category: 'component', layer: 'function' },
          source: 'agent',
          step: 'agent:classify',
          reason: '测试业务组件分类',
          evidence: [],
          confidence: 0.95,
        },
      ],
      { actor: 'agent', channel: 'mcp' },
    );
    expect(applyRes.updated).toBe(1);
    expect(applyRes.activityId).toBeDefined();

    // 验证 facts.json 已更新
    const factsAfterApply = await codial.facts();
    const updatedUnit = factsAfterApply.units.find((u) => u.id === unit!.id);
    expect(updatedUnit?.role.category).toBe('component');
    expect(updatedUnit?.role.layer).toBe('function');

    // 验证 activity.jsonl 含 GitAnchor
    const list = await codial.listActivity({ limit: 10 });
    const classifyEntry = list.items.find((i) => i.id === applyRes.activityId);
    expect(classifyEntry).toBeDefined();
    expect(classifyEntry?.actor).toBe('agent');
    expect(classifyEntry?.channel).toBe('mcp');
    expect(classifyEntry?.action).toBe('classify.apply');
    expect(classifyEntry?.gitAnchors?.[0]?.projectId).toBe('backend');
    expect(classifyEntry?.gitAnchors?.[0]?.commit).toMatch(/^[0-9a-f]{40}$/);

    // 2. 按日志批次回撤（无需重新 scan 即恢复 facts.json）
    const revertRes = await codial.revertActivity(applyRes.activityId!, {
      actor: 'human',
      channel: 'http',
    });
    expect(revertRes.restoredCount).toBe(1);
    expect(revertRes.auditEntry.action).toBe('activity.revert');
    expect(revertRes.auditEntry.revertedEntryId).toBe(applyRes.activityId);

    const factsAfterRevert = await codial.facts();
    const revertedUnit = factsAfterRevert.units.find((u) => u.id === unit!.id);
    expect(revertedUnit?.role).toEqual(originalRole);

    const overrides = await codial.overlayDiff();
    expect(overrides.classificationOverrides.total).toBe(0);
  });

  it('MCP Server 注册了 codial_activity_list 与 codial_activity_revert 工具', () => {
    const { server } = createMcpServer({ root: workspaceDir });
    const registered =
      (server as unknown as { _registeredTools?: Record<string, unknown> })._registeredTools ?? {};
    expect(Object.keys(registered)).toContain('codial_activity_list');
    expect(Object.keys(registered)).toContain('codial_activity_revert');
  });
});
