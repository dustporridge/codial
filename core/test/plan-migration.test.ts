import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { createCodial } from '../src/kernel/codial.js';
import { CodialDatabase } from '../src/kernel/db/database.js';
import { FACTS_VERSION } from '../src/kernel/store/factsStore.js';

const tempDirs: string[] = [];

async function makeTempDir(prefix: string): Promise<string> {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(async () => {
  await Promise.all(tempDirs.splice(0).map((d) => fs.rm(d, { recursive: true, force: true })));
});

describe('P5 unified SQLite plan & FACTS_VERSION = 4', () => {
  it('uses FACTS_VERSION = 4', () => {
    expect(FACTS_VERSION).toBe(4);
  });

  it('auto-migrates facts.modules semantics in codial.db into unified plan', async () => {
    const ws = await makeTempDir('codial-p5-mig-');
    const codialDir = path.join(ws, 'codial');
    await fs.mkdir(codialDir, { recursive: true });

    const db = new CodialDatabase(codialDir);
    try {
      db.writeFacts({
        version: FACTS_VERSION,
        generatedAt: new Date().toISOString(),
        project: { name: 'legacy-ws' },
        modules: [
          {
            id: 'auth',
            name: '认证域',
            summary: '登录与鉴权',
            purpose: '提供统一登录能力',
            owner: 'alice',
          },
        ],
        bindings: [{ moduleId: 'auth', unitId: 'app:com.demo.AuthController', confirmedBy: 'human' }],
        units: [],
        tables: [],
      });
    } finally {
      db.close();
    }

    const codial = createCodial(ws);
    const plan = await codial.getPlan();
    expect(plan.modules).toHaveLength(1);
    expect(plan.modules[0]).toMatchObject({
      id: 'auth',
      name: '认证域',
      summary: '登录与鉴权',
      purpose: '提供统一登录能力',
      owner: 'alice',
    });
    expect(plan.bindings).toHaveLength(1);

    // plan should now be persisted in codial.db
    const dbCheck = new CodialDatabase(codialDir);
    try {
      const stored = dbCheck.readPlan();
      expect(stored?.version).toBe(1);
      expect(stored?.modules).toHaveLength(1);
    } finally {
      dbCheck.close();
    }
  });

  it('proposes, applies, and projects plan modules onto facts.modules across re-scans', async () => {
    const ws = await makeTempDir('codial-p5-scan-');
    const proj = path.join(ws, 'app');
    await fs.mkdir(path.join(proj, 'src', 'main', 'java', 'com', 'demo'), { recursive: true });
    await fs.writeFile(
      path.join(proj, 'src', 'main', 'java', 'com', 'demo', 'OrderService.java'),
      'package com.demo;\npublic class OrderService { public void create() {} }\n',
    );

    const codial = createCodial(ws);
    await codial.addProject({ id: 'app', path: proj, stack: 'java' });
    const first = await codial.scan();
    const orderUnit = first.units?.find((u) => u.fqn === 'com.demo.OrderService');
    expect(orderUnit).toBeDefined();

    await codial.proposePlan([
      {
        id: 'order',
        name: '订单模块',
        summary: '订单创建与流转',
        members: [{ unitId: orderUnit!.id, file: orderUnit!.file, belong: 'primary' }],
      },
    ]);
    const applied = await codial.applyPlan('human');
    expect(applied.modules).toHaveLength(1);
    expect(applied.modules[0]?.confirmedBy).toBe('human');

    // Legacy domain APIs read seamlessly from plan.json
    const domains = await codial.listDomains();
    expect(domains[0]?.id).toBe('order');

    // Full re-scan projects plan.modules into facts.modules
    const rescanned = await codial.scan();
    const projected = rescanned.modules.find((m) => m.id === 'order');
    expect(projected?.name).toBe('订单模块');
    expect(projected?.summary).toBe('订单创建与流转');
  });
});
