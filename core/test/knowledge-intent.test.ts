import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { createCodial } from '../src/kernel/codial.js';
import { createMcpServer } from '../src/expose/mcp/index.js';

describe('Step 2 & Step 3：意图契约、跨工程业务模块与四级知识绑定', async () => {
  const tmpRoot = await fs.mkdtemp(path.join(os.tmpdir(), 'codial-k23-'));
  const prevHome = process.env.CODIAL_HOME;
  process.env.CODIAL_HOME = path.join(tmpRoot, 'home');

  const projectDir = path.join(tmpRoot, 'backend');
  await fs.mkdir(path.join(projectDir, 'src'), { recursive: true });
  await fs.writeFile(
    path.join(projectDir, 'src', 'AuthController.java'),
    [
      '@RestController',
      '@RequestMapping("/api/auth")',
      'public class AuthController {',
      '  @PostMapping("/login")',
      '  public String login(String username) { return "ok"; }',
      '}',
    ].join('\n'),
    'utf8',
  );

  const workspaceDir = path.join(tmpRoot, 'ws');
  await fs.mkdir(path.join(workspaceDir, 'codial'), { recursive: true });
  await fs.writeFile(
    path.join(workspaceDir, 'codial', 'workspace.json'),
    JSON.stringify(
      {
        version: 1,
        name: 'k23-ws',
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

  it('支持 intent.md 读写、chainIds 模块规划与四级知识绑定自底向上聚合', async () => {
    const codial = createCodial(workspaceDir);
    const facts = await codial.scan({}, { actor: 'human', channel: 'cli' });
    const unit = facts.units.find((u) => u.fqn.endsWith('AuthController'));
    expect(unit).toBeDefined();
    const entry = facts.entries.find((e) => e.ownerUnitId === unit!.id);
    expect(entry).toBeDefined();

    // 1. intent.md
    await codial.saveIntent('# 意图\n- auth: 认证授权模块\n', { actor: 'human', channel: 'http' });
    const intent = await codial.getIntent();
    expect(intent.exists).toBe(true);
    expect(intent.content).toContain('auth');

    // 2. chainIds 规划
    await codial.proposePlan([
      {
        id: 'auth',
        name: '认证授权',
        chainIds: [{ chainId: entry!.id, belong: 'primary' }],
        members: [{ unitId: unit!.id, file: unit!.file, belong: 'primary' }],
      },
    ]);
    const plan = await codial.applyPlan('agent', { actor: 'agent', channel: 'mcp' });
    expect(plan.modules[0]?.chainIds?.[0]).toEqual({ chainId: entry!.id, belong: 'primary' });

    // 2.1 粗粒度模块节点视图（module:auth）
    const modRel = await codial.relations('module:auth');
    expect(modRel).not.toBeNull();
    expect(modRel!.nodes.some((n) => n.id === unit!.id)).toBe(true);

    // 3. 模块级文档 + 单元级 Skill 绑定 + 自底向上 targetContext 聚合
    const docRes = await codial.createAnnotationDoc({
      target: { kind: 'module', id: 'auth' },
      title: '认证模块架构设计',
      kind: 'design',
    });
    expect(docRes.filePath).toMatch(/^codial\/docs\/.+\.md$/);

    const skillRes = await codial.createAnnotationSkill({
      target: { kind: 'unit', id: unit!.id },
      id: 'auth-controller-rule',
      description: 'AuthController 改造规范',
    });
    expect(skillRes.filePath).toBe('codial/skills/auth-controller-rule/SKILL.md');

    const methodCtx = await codial.targetContext({
      kind: 'method',
      id: `${unit!.id}#login`,
    });
    expect(methodCtx.docs.some((d) => d.title === '认证模块架构设计')).toBe(true);
    expect(methodCtx.skills.some((s) => s.id === 'auth-controller-rule')).toBe(true);

    // 4. context() 聚合 intent / annotations / requirements
    const modCtx = (await codial.context('auth')) as {
      intent?: string;
      annotations?: unknown[];
    };
    expect(modCtx.intent).toContain('auth');
    expect(modCtx.annotations?.length).toBeGreaterThanOrEqual(2);

    // 5. 悬空绑定与签名漂移检查
    await codial.upsertAnnotation({
      target: { kind: 'unit', id: 'backend:java:MissingClass' },
      goal: '已删除类',
    });
    const drifts = await codial.check();
    expect(drifts.some((d) => d.rule === 'binding.orphaned' && d.subject === 'backend:java:MissingClass')).toBe(
      true,
    );
  });

  it('MCP Server 注册了 Step 2 & Step 3 新工具', () => {
    const { server } = createMcpServer({ root: workspaceDir });
    const registered =
      (server as unknown as { _registeredTools?: Record<string, unknown> })._registeredTools ?? {};
    const names = Object.keys(registered);
    expect(names).toContain('codial_intent_get');
    expect(names).toContain('codial_intent_set');
    expect(names).toContain('codial_annotations_list');
    expect(names).toContain('codial_annotation_set');
    expect(names).toContain('codial_doc_create');
    expect(names).toContain('codial_skill_create');
    expect(names).toContain('codial_target_context');
  });
});
