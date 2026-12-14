import fs from 'node:fs';
import path from 'node:path';
import Database from 'better-sqlite3';
import type {
  CodeUnit,
  Facts,
  TableSnapshot,
} from '../ir/index.js';
import type { Link } from '../ir/link.js';
import {
  buildFunctionalChains,
  buildModuleOverview,
  moduleChainLinks,
  type FunctionalChain,
  type ModuleChainLink,
} from '../../analysis/graph/functionalChains.js';
import { analyzeModules, type ModuleAnalysis } from '../../analysis/planning/projectModules.js';
import type { PlanFile, PlanModule } from '../../analysis/planning/plan.js';
import type { ClassificationDecision, OverridesFile } from '../../analysis/classify/decisions.js';
import type { ChainOverridesFile } from '../store/chainOverrideStore.js';
import type { AnnotationsFile, UnitAnnotation } from '../store/annotationStore.js';
import type { ActivityEntry } from '../store/activityStore.js';
import { CODIAL_DB_DDL, CODIAL_DB_SCHEMA_VERSION } from './schema.js';

export interface UnitSummaryRow {
  id: string;
  projectId: string;
  stack: string;
  fqn: string;
  file: string;
  kind: string;
  category: string;
  layer: string | null;
  roleSource: string | null;
  methodCount: number;
  fieldCount: number;
}

export interface FchainPreviewRow {
  id: string;
  projectId: string;
  stack: string;
  label: string;
  anchorKind: string;
  anchorUnit: string;
  anchorMethod: string | null;
  anchorFile: string;
  entryCount: number;
  foundationCount: number;
  tableCount: number;
  dataCount: number;
  supportCount: number;
}

export interface FchainUnitPreviewRow {
  fchainId: string;
  unitId: string;
  role: string;
  label: string;
  file: string;
  kind?: string;
  category?: string;
  layer?: string | null;
  methodCount?: number;
}

export class CodialDatabase {
  readonly db: Database.Database;
  readonly dbPath: string;

  constructor(codialDir: string) {
    fs.mkdirSync(codialDir, { recursive: true });
    this.dbPath = path.join(codialDir, 'codial.db');
    this.db = new Database(this.dbPath);
    this.db.exec(CODIAL_DB_DDL);
    this.setMeta('schema_version', String(CODIAL_DB_SCHEMA_VERSION));
  }

  close(): void {
    this.db.close();
  }

  getMeta(key: string): string | undefined {
    const row = this.db.prepare('SELECT value FROM meta WHERE key = ?').get(key) as
      | { value: string }
      | undefined;
    return row?.value;
  }

  setMeta(key: string, value: string): void {
    this.db
      .prepare('INSERT INTO meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value')
      .run(key, value);
  }

  transaction<T>(fn: () => T): T {
    return this.db.transaction(fn)();
  }

  /** 将扫描结果、边与模块规划原子写入 SQLite 并物化 L2/L3。 */
  materializeAll(facts: Facts, links: Link[], plan?: PlanFile, fileHashes?: Map<string, string>): void {
    this.transaction(() => {
      // L0: projects & db_tables
      this.db.prepare('DELETE FROM projects').run();
      const insProj = this.db.prepare(
        'INSERT OR REPLACE INTO projects(id, name, path, stacks_json, unit_count, route_count, table_count, errors_json, scanned_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)',
      );
      const now = new Date().toISOString();
      for (const p of facts.projects ?? []) {
        insProj.run(
          p.id,
          p.id,
          p.path,
          JSON.stringify(p.stacks ?? []),
          p.unitCount ?? 0,
          p.routeCount ?? 0,
          p.tableCount ?? 0,
          p.errors ? JSON.stringify(p.errors) : null,
          now,
        );
      }

      this.db.prepare('DELETE FROM db_tables').run();
      const insTbl = this.db.prepare(
        'INSERT OR REPLACE INTO db_tables(key, db, schema_name, comment, column_count, raw_json) VALUES(?, ?, ?, ?, ?, ?)',
      );
      for (const t of (facts.tables ?? []) as TableSnapshot[]) {
        insTbl.run(
          t.key,
          t.db ?? null,
          t.schema ?? null,
          t.comment ?? null,
          t.columns?.length ?? 0,
          JSON.stringify(t),
        );
      }

      // L1: units, unit_methods, unit_fields, unit_tables, method_edges, code_links, entries, raw_chains
      this.db.prepare('DELETE FROM units').run();
      this.db.prepare('DELETE FROM unit_methods').run();
      this.db.prepare('DELETE FROM unit_fields').run();
      this.db.prepare('DELETE FROM unit_tables').run();
      this.db.prepare('DELETE FROM method_edges').run();
      this.db.prepare('DELETE FROM code_links').run();
      this.db.prepare('DELETE FROM entries').run();
      this.db.prepare('DELETE FROM raw_chains').run();

      const insUnit = this.db.prepare(
        `INSERT OR REPLACE INTO units(id, project_id, stack, fqn, file, kind, category, layer, role_source, method_count, field_count, file_hash, raw_json)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      );
      const insMethod = this.db.prepare(
        'INSERT OR IGNORE INTO unit_methods(unit_id, name, signature, visibility, helper, ord) VALUES(?, ?, ?, ?, ?, ?)',
      );
      const insField = this.db.prepare(
        'INSERT OR IGNORE INTO unit_fields(unit_id, name, type, required, comment, ord) VALUES(?, ?, ?, ?, ?, ?)',
      );
      const insUnitTable = this.db.prepare(
        'INSERT OR IGNORE INTO unit_tables(unit_id, table_key) VALUES(?, ?)',
      );

      for (const u of facts.units ?? []) {
        const fh = fileHashes?.get(`${u.projectId}:${u.file}`) ?? null;
        insUnit.run(
          u.id,
          u.projectId,
          u.stack,
          u.fqn,
          u.file,
          u.kind,
          u.role.category,
          u.role.layer ?? null,
          u.role.roleSource ?? null,
          u.methods?.length ?? 0,
          u.fields?.length ?? 0,
          fh,
          JSON.stringify(u),
        );
        (u.methods ?? []).forEach((m, idx) => {
          insMethod.run(
            u.id,
            m.name,
            (m as { ret?: string }).ret ?? null,
            m.visibility ?? null,
            m.internal ? 1 : 0,
            idx,
          );
        });
        (u.fields ?? []).forEach((f, idx) => {
          insField.run(u.id, f.name, f.type ?? null, f.required ? 1 : 0, f.comment ?? null, idx);
        });
        const touchedTables = Array.isArray(u.touches)
          ? u.touches
          : ((u.touches as { tables?: string[] } | undefined)?.tables ?? []);
        for (const t of touchedTables) {
          insUnitTable.run(u.id, t);
        }
      }

      const insME = this.db.prepare(
        'INSERT INTO method_edges(from_node, to_node, from_unit, to_unit, via, confidence) VALUES(?, ?, ?, ?, ?, ?)',
      );
      for (const me of facts.methodEdges ?? []) {
        const fu = me.from.includes('#') ? me.from.slice(0, me.from.indexOf('#')) : me.from;
        const tu = me.to.includes('#') ? me.to.slice(0, me.to.indexOf('#')) : me.to;
        insME.run(me.from, me.to, fu, tu, me.via, me.confidence);
      }

      const insLink = this.db.prepare(
        'INSERT INTO code_links(from_id, to_id, kind, via, confidence, table_key, note) VALUES(?, ?, ?, ?, ?, ?, ?)',
      );
      for (const l of links) {
        insLink.run(
          l.from,
          l.to,
          l.kind,
          l.via ?? null,
          l.confidence ?? 1.0,
          l.tableKey ?? null,
          l.note ?? null,
        );
      }

      const insEntry = this.db.prepare(
        'INSERT OR REPLACE INTO entries(id, project_id, stack, kind, label, path, method, owner_unit_id, handler, raw_json) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
      );
      for (const e of facts.entries ?? []) {
        insEntry.run(
          e.id,
          e.projectId,
          e.stack,
          e.kind,
          e.label,
          e.path ?? null,
          e.method ?? null,
          e.ownerUnitId ?? null,
          e.handler ?? null,
          JSON.stringify(e),
        );
      }

      const insChain = this.db.prepare(
        'INSERT OR REPLACE INTO raw_chains(id, project_id, entry_id, raw_json) VALUES(?, ?, ?, ?)',
      );
      for (const c of facts.chains ?? []) {
        insChain.run(c.id, c.projectId, c.entryId, JSON.stringify(c));
      }

      // L2: 物化功能链路 fchains*
      const fcs = buildFunctionalChains({
        units: facts.units ?? [],
        entries: facts.entries ?? [],
        chains: facts.chains ?? [],
        methodEdges: facts.methodEdges ?? [],
        links,
      });

      this.db.prepare('DELETE FROM fchains').run();
      this.db.prepare('DELETE FROM fchain_entries').run();
      this.db.prepare('DELETE FROM fchain_units').run();
      this.db.prepare('DELETE FROM fchain_tables').run();
      this.db.prepare('DELETE FROM fchain_links').run();

      const insFC = this.db.prepare(
        `INSERT OR REPLACE INTO fchains(id, project_id, stack, label, anchor_kind, anchor_unit, anchor_method, anchor_file,
          entry_count, foundation_count, table_count, data_count, support_count, raw_json)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      );
      const insFCE = this.db.prepare(
        'INSERT OR IGNORE INTO fchain_entries(fchain_id, entry_id, label, path, method, owner_unit) VALUES(?, ?, ?, ?, ?, ?)',
      );
      const insFCU = this.db.prepare(
        'INSERT OR IGNORE INTO fchain_units(fchain_id, unit_id, role, label, file) VALUES(?, ?, ?, ?, ?)',
      );
      const insFCT = this.db.prepare(
        'INSERT OR IGNORE INTO fchain_tables(fchain_id, table_key) VALUES(?, ?)',
      );
      const insCall = this.db.prepare(
        "INSERT OR IGNORE INTO fchain_links(from_fchain, to_fchain, kind, label) VALUES(?, ?, 'call', '调用')",
      );

      for (const fc of fcs) {
        insFC.run(
          fc.id,
          fc.projectId,
          fc.stack,
          fc.label,
          fc.anchorKind,
          fc.anchorUnitId,
          fc.anchorMethod ?? null,
          fc.anchorFile,
          fc.entries.length,
          fc.foundations.length,
          fc.tables.length,
          fc.dataUnits.length,
          fc.supportUnits.length,
          JSON.stringify(fc),
        );
        for (const e of fc.entries) {
          insFCE.run(fc.id, e.id, e.label, e.path ?? null, e.method ?? null, e.ownerUnitId ?? null);
          if (e.ownerUnitId) {
            insFCU.run(fc.id, e.ownerUnitId, 'entry', e.label, fc.anchorFile);
          }
        }
        insFCU.run(
          fc.id,
          fc.anchorUnitId,
          fc.anchorKind === 'function' ? 'function' : 'entry',
          fc.label,
          fc.anchorFile,
        );
        for (const f of fc.foundations) insFCU.run(fc.id, f.unitId, 'foundation', f.label, f.file);
        for (const d of fc.dataUnits) insFCU.run(fc.id, d.unitId, 'data', d.label, d.file);
        for (const s of fc.supportUnits) insFCU.run(fc.id, s.unitId, 'support', s.label, s.file);
        for (const t of fc.tables) insFCT.run(fc.id, t);
        // L2 调用关系独立于模块规划，跨模块调用也要保留。
        for (const to of fc.calledChainIds ?? []) insCall.run(fc.id, to);
      }

      // L3: 物化业务模块与功能链路关联
      this.materializeModules(plan ?? { version: 1, modules: [] }, facts, links, fcs);

      this.setMeta('facts_version', String(facts.version ?? 4));
      this.setMeta('migrated_json', '1');
    });
  }

  moduleAnalysis(): ModuleAnalysis | undefined {
    const raw = this.getMeta('module_analysis_v1');
    return raw ? JSON.parse(raw) as ModuleAnalysis : undefined;
  }

  materializeModules(plan: PlanFile, facts: Facts, links: Link[], fcs?: FunctionalChain[]): void {
    this.db.prepare('DELETE FROM modules').run();
    this.db.prepare('DELETE FROM module_fchains').run();
    this.db.prepare('DELETE FROM module_links').run();
    this.db.prepare('DELETE FROM module_tables').run();

    const insMod = this.db.prepare(
      `INSERT OR REPLACE INTO modules(id, name, summary, purpose, status, fchain_count, project_count, table_count, raw_json)
       VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    );
    const insMF = this.db.prepare(
      'INSERT OR IGNORE INTO module_fchains(module_id, fchain_id, belong) VALUES(?, ?, ?)',
    );
    const insML = this.db.prepare(
      'INSERT OR IGNORE INTO module_links(from_module, to_module, kind) VALUES(?, ?, ?)',
    );
    const insMT = this.db.prepare(
      'INSERT OR IGNORE INTO module_tables(module_id, table_key) VALUES(?, ?)',
    );
    const insFCL = this.db.prepare(
      'INSERT OR IGNORE INTO fchain_links(from_fchain, to_fchain, kind, label) VALUES(?, ?, ?, ?)',
    );

    const input = {
      units: facts.units ?? [], entries: facts.entries ?? [], chains: facts.chains ?? [],
      methodEdges: facts.methodEdges, links,
    };
    const allChains = fcs ?? buildFunctionalChains(input);
    const analysis = analyzeModules(allChains, input.units, input.entries, plan, this.moduleAnalysis());
    this.setMeta('module_analysis_v1', JSON.stringify(analysis));
    const byId = new Map(allChains.map(fc => [fc.id, fc]));
    for (const mod of analysis.modules) {
      const selected = mod.status === 'automatic'
        ? mod.chainIds!.map(r => byId.get(r.chainId)!)
        : allChains;
      const ov = mod.status === 'automatic' ? {
        functionalChains: selected, lanes: [mod.projectId],
        tables: [...new Set(selected.flatMap(fc => fc.tables))],
        chainLinks: moduleChainLinks(selected),
      } : buildModuleOverview(mod, input, selected);
      insMod.run(
        mod.id,
        mod.name ?? null,
        mod.summary ?? null,
        mod.purpose ?? null,
        mod.status ?? 'confirmed',
        ov.functionalChains.length,
        ov.lanes.length,
        ov.tables.length,
        JSON.stringify(mod),
      );
      const refs = new Map(mod.chainIds?.map(r => [r.chainId, r]));
      for (const fc of ov.functionalChains) {
        const ref = refs.get(fc.id) ?? fc.sourceChainIds.map(id => refs.get(id)).find(Boolean);
        insMF.run(mod.id, fc.id, ref?.belong ?? 'primary');
      }
      for (const lk of ov.chainLinks) {
        insFCL.run(lk.fromChainId, lk.toChainId, lk.kind, lk.label ?? null);
      }
      for (const dep of mod.dependsOn ?? []) {
        insML.run(mod.id, dep, 'dependsOn');
      }
      for (const t of ov.tables) {
        insMT.run(mod.id, t);
      }
    }
  }

  /** 只读模块行，避免每次下钻都解析全工作区的归属依据和接口匹配。 */
  queryModule(moduleId: string): PlanModule | undefined {
    const row = this.db.prepare('SELECT raw_json FROM modules WHERE id = ?').get(moduleId) as
      { raw_json: string } | undefined;
    return row ? JSON.parse(row.raw_json) as PlanModule : undefined;
  }

  queryModules(): PlanModule[] {
    const rows = this.db.prepare('SELECT raw_json FROM modules ORDER BY id').all() as { raw_json: string }[];
    return rows.map(row => JSON.parse(row.raw_json) as PlanModule);
  }

  /** L3 -> L2：查询某业务模块下的功能链路预览（不拉取底层类细节）。 */
  queryModuleFchains(moduleId: string): {
    chains: FchainPreviewRow[];
    links: ModuleChainLink[];
    tables: string[];
  } {
    const chains = this.db
      .prepare(
        `SELECT f.id, f.project_id as projectId, f.stack, f.label, f.anchor_kind as anchorKind,
                f.anchor_unit as anchorUnit, f.anchor_method as anchorMethod, f.anchor_file as anchorFile,
                f.entry_count as entryCount, f.foundation_count as foundationCount,
                f.table_count as tableCount, f.data_count as dataCount, f.support_count as supportCount
         FROM module_fchains mf
         JOIN fchains f ON f.id = mf.fchain_id
         WHERE mf.module_id = ?
         ORDER BY f.entry_count DESC, f.label ASC`,
      )
      .all(moduleId) as FchainPreviewRow[];

    const links = this.db.prepare(
      `SELECT l.from_fchain as fromChainId, l.to_fchain as toChainId, l.kind, l.label
       FROM module_fchains a JOIN fchain_links l ON l.from_fchain = a.fchain_id
       JOIN module_fchains b ON b.module_id = a.module_id AND b.fchain_id = l.to_fchain
       WHERE a.module_id = ?`,
    ).all(moduleId) as ModuleChainLink[];
    const tables = (
      this.db
        .prepare('SELECT table_key FROM module_tables WHERE module_id = ? ORDER BY table_key')
        .all(moduleId) as { table_key: string }[]
    ).map((r) => r.table_key);

    return { chains, links, tables };
  }

  /** L2 -> L1：查询某条功能链路内的类预览（仅摘要列，不含 methods/fields 大数组）。 */
  queryFchainUnitPreviews(fchainId: string): FchainUnitPreviewRow[] {
    return this.db
      .prepare(
        `SELECT fu.fchain_id as fchainId, fu.unit_id as unitId, fu.role, fu.label, fu.file,
                u.kind, u.category, u.layer, u.method_count as methodCount
         FROM fchain_units fu
         LEFT JOIN units u ON u.id = fu.unit_id
         WHERE fu.fchain_id = ?
         ORDER BY CASE fu.role
           WHEN 'entry' THEN 1
           WHEN 'function' THEN 2
           WHEN 'foundation' THEN 3
           WHEN 'data' THEN 4
           ELSE 5 END, fu.label ASC`,
      )
      .all(fchainId) as FchainUnitPreviewRow[];
  }

  /** L1 分层分页查询工程内的类摘要（避免一次加载全量 CodeUnit[] 导致卡顿）。 */
  queryProjectUnits(
    projectId: string,
    opts?: { layer?: string; category?: string; page?: number; pageSize?: number },
  ): { items: UnitSummaryRow[]; total: number } {
    const where: string[] = ['project_id = ?'];
    const params: unknown[] = [projectId];
    if (opts?.layer) {
      where.push('layer = ?');
      params.push(opts.layer);
    }
    if (opts?.category) {
      where.push('category = ?');
      params.push(opts.category);
    }
    const whereSql = where.join(' AND ');
    const countRow = this.db
      .prepare(`SELECT COUNT(*) as cnt FROM units WHERE ${whereSql}`)
      .get(...params) as { cnt: number };

    const page = Math.max(1, opts?.page ?? 1);
    const pageSize = Math.min(500, Math.max(1, opts?.pageSize ?? 200));
    const offset = (page - 1) * pageSize;

    const items = this.db
      .prepare(
        `SELECT id, project_id as projectId, stack, fqn, file, kind, category, layer,
                role_source as roleSource, method_count as methodCount, field_count as fieldCount
         FROM units
         WHERE ${whereSql}
         ORDER BY fqn ASC
         LIMIT ? OFFSET ?`,
      )
      .all(...params, pageSize, offset) as UnitSummaryRow[];

    return { items, total: countRow.cnt };
  }

  /** 读取所有或指定工程的 FunctionalChain（从物化表直读）。 */
  queryFunctionalChains(projectId?: string): FunctionalChain[] {
    const rows = (
      projectId
        ? this.db
            .prepare(
              'SELECT raw_json FROM fchains WHERE project_id = ? ORDER BY entry_count DESC, label ASC',
            )
            .all(projectId)
        : this.db
            .prepare('SELECT raw_json FROM fchains ORDER BY entry_count DESC, label ASC')
            .all()
    ) as { raw_json: string }[];
    return rows.map((r) => JSON.parse(r.raw_json) as FunctionalChain);
  }

  /** 读取某工程的文件哈希映射（用于 Phase 4 增量扫描）。 */
  getProjectFileHashes(projectId: string): Map<string, string> {
    const rows = this.db
      .prepare('SELECT file, file_hash FROM units WHERE project_id = ? AND file_hash IS NOT NULL')
      .all(projectId) as { file: string; file_hash: string }[];
    const map = new Map<string, string>();
    for (const r of rows) map.set(r.file, r.file_hash);
    return map;
  }

  /** 按文件读取已缓存的 CodeUnit（用于 Phase 4 增量扫描复用未修改文件的单元）。 */
  getProjectUnitsByFile(projectId: string): Map<string, CodeUnit[]> {
    const rows = this.db
      .prepare('SELECT file, raw_json FROM units WHERE project_id = ?')
      .all(projectId) as { file: string; raw_json: string }[];
    const map = new Map<string, CodeUnit[]>();
    for (const r of rows) {
      const arr = map.get(r.file) ?? [];
      arr.push(JSON.parse(r.raw_json) as CodeUnit);
      map.set(r.file, arr);
    }
    return map;
  }

  // ── 统一 SQLite 持久化读写（替代历史 JSON 文件） ──

  hasFacts(): boolean {
    return this.getMeta('facts_json') !== undefined;
  }

  readFactsRaw(): Facts | null {
    const raw = this.getMeta('facts_json');
    if (raw === undefined) return null;
    return JSON.parse(raw) as Facts;
  }

  writeFacts(facts: Facts): void {
    this.setMeta('facts_json', JSON.stringify(facts));
    this.setMeta('facts_version', String(facts.version));
  }

  readLinks(): Link[] {
    const raw = this.getMeta('links_json');
    if (raw) {
      const parsed = JSON.parse(raw) as Link[];
      if (Array.isArray(parsed)) return parsed;
    }
    const rows = this.db
      .prepare('SELECT from_id, to_id, kind, via, confidence, table_key, note FROM code_links')
      .all() as {
      from_id: string;
      to_id: string;
      kind: string;
      via: string | null;
      confidence: number;
      table_key: string | null;
      note: string | null;
    }[];
    return rows.map((r) => ({
      from: r.from_id,
      to: r.to_id,
      kind: r.kind as Link['kind'],
      confidence: r.confidence ?? 1,
      ...(r.via ? { via: r.via } : {}),
      ...(r.table_key ? { tableKey: r.table_key } : {}),
      ...(r.note ? { note: r.note } : {}),
    }));
  }

  writeLinks(links: Link[]): void {
    this.transaction(() => {
      this.setMeta('links_json', JSON.stringify(links));
      this.db.prepare('DELETE FROM code_links').run();
      const stmt = this.db.prepare(
        'INSERT INTO code_links(from_id, to_id, kind, via, confidence, table_key, note) VALUES(?, ?, ?, ?, ?, ?, ?)',
      );
      for (const l of links) {
        stmt.run(
          l.from,
          l.to,
          l.kind,
          l.via ?? null,
          l.confidence ?? 1,
          l.tableKey ?? null,
          l.note ?? null,
        );
      }
    });
  }

  readOverrides(): OverridesFile {
    const rows = this.db
      .prepare('SELECT raw_json FROM overrides ORDER BY key ASC')
      .all() as { raw_json: string }[];
    return {
      version: 1,
      updatedAt: this.getMeta('overrides_updated_at'),
      decisions: rows.map((r) => JSON.parse(r.raw_json) as ClassificationDecision),
    };
  }

  writeOverrides(file: OverridesFile): void {
    this.transaction(() => {
      this.db.prepare('DELETE FROM overrides').run();
      const stmt = this.db.prepare(
        `INSERT INTO overrides(key, unit_id, method, role_json, source, confidence, reason, fingerprint, raw_json)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      );
      for (const d of file.decisions) {
        const key = d.target.method ? `${d.target.unitId}#${d.target.method}` : d.target.unitId;
        stmt.run(
          key,
          d.target.unitId,
          d.target.method ?? null,
          JSON.stringify(d.role),
          d.source,
          d.confidence ?? null,
          d.reason ?? null,
          d.fingerprint ?? null,
          JSON.stringify(d),
        );
      }
      if (file.updatedAt) {
        this.setMeta('overrides_updated_at', file.updatedAt);
      }
    });
  }

  readChainOverrides(): ChainOverridesFile {
    const row = this.db
      .prepare("SELECT raw_json FROM chain_overrides WHERE id = 'default'")
      .get() as { raw_json: string } | undefined;
    if (!row) return { version: 1, proposals: [], patches: [] };
    const parsed = JSON.parse(row.raw_json) as Partial<ChainOverridesFile>;
    return {
      version: 1,
      updatedAt: parsed.updatedAt,
      proposals: Array.isArray(parsed.proposals) ? parsed.proposals : [],
      patches: Array.isArray(parsed.patches) ? parsed.patches : [],
    };
  }

  writeChainOverrides(file: ChainOverridesFile): void {
    this.db
      .prepare(
        `INSERT INTO chain_overrides(id, raw_json) VALUES('default', ?)
         ON CONFLICT(id) DO UPDATE SET raw_json=excluded.raw_json`,
      )
      .run(JSON.stringify(file));
  }

  hasPlan(): boolean {
    return this.getMeta('plan_json') !== undefined;
  }

  readPlan(): PlanFile | null {
    const raw = this.getMeta('plan_json');
    if (!raw) return null;
    const parsed = JSON.parse(raw) as PlanFile;
    if (parsed.version !== 1 || !Array.isArray(parsed.modules)) {
      return { version: 1, modules: [] };
    }
    return parsed;
  }

  writePlan(plan: PlanFile): void {
    this.setMeta('plan_json', JSON.stringify(plan));
  }

  readAnnotations(): AnnotationsFile {
    const rows = this.db
      .prepare('SELECT raw_json FROM annotations ORDER BY id ASC')
      .all() as { raw_json: string }[];
    return {
      version: 1,
      updatedAt: this.getMeta('annotations_updated_at'),
      annotations: rows.map((r) => JSON.parse(r.raw_json) as UnitAnnotation),
    };
  }

  writeAnnotations(file: AnnotationsFile): void {
    this.transaction(() => {
      this.db.prepare('DELETE FROM annotations').run();
      const stmt = this.db.prepare(
        `INSERT INTO annotations(id, target_kind, target_id, goal, status, raw_json)
         VALUES(?, ?, ?, ?, ?, ?)`,
      );
      for (const a of file.annotations) {
        const id = `${a.target.kind}:${a.target.id}`;
        stmt.run(id, a.target.kind, a.target.id, a.goal ?? null, a.status ?? null, JSON.stringify(a));
      }
      if (file.updatedAt) {
        this.setMeta('annotations_updated_at', file.updatedAt);
      }
    });
  }

  appendActivity(entry: ActivityEntry): void {
    this.db
      .prepare(
        `INSERT INTO activity_logs(id, timestamp, kind, raw_json)
         VALUES(?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET timestamp=excluded.timestamp, kind=excluded.kind, raw_json=excluded.raw_json`,
      )
      .run(entry.id, entry.at, entry.action, JSON.stringify(entry));
  }

  readActivities(): ActivityEntry[] {
    const rows = this.db
      .prepare('SELECT raw_json FROM activity_logs ORDER BY rowid ASC')
      .all() as { raw_json: string }[];
    return rows.map((r) => JSON.parse(r.raw_json) as ActivityEntry);
  }
}
