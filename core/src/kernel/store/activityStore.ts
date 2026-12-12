import crypto from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import type { GitAnchor } from './gitAnchor.js';
import type { WorkspacePaths } from './paths.js';

export type ActivityActor = 'agent' | 'human' | 'system';
export type ActivityChannel = 'mcp' | 'http' | 'cli';
export type ActivityAction =
  | 'classify.apply'
  | 'classify.revert'
  | 'chain.propose'
  | 'chain.apply'
  | 'chain.revert'
  | 'plan.propose'
  | 'plan.apply'
  | 'activity.revert'
  | 'scan';

export interface ActivityItem {
  target: string;
  before?: unknown;
  after?: unknown;
  reason?: string;
  confidence?: number;
}

export interface ActivityEntry {
  id: string;
  at: string;
  actor: ActivityActor;
  channel: ActivityChannel;
  action: ActivityAction;
  summary: string;
  revertedEntryId?: string;
  gitAnchors?: GitAnchor[];
  items?: ActivityItem[];
}

export interface ActivityListOptions {
  limit?: number;
  actor?: ActivityActor;
  action?: ActivityAction;
  target?: string;
}

export interface ActivityMeta {
  actor?: ActivityActor;
  channel?: ActivityChannel;
}

/**
 * 工作区操作审计日志 —— `codial/activity.jsonl`（Append-Only）。
 *
 * 记录分类、链路补丁、模块规划与扫描变更，附带 before/after 与工程 Git 锚点，
 * 支持按日志条目 ID 整批回撤。
 */
export class ActivityStore {
  constructor(private readonly paths: WorkspacePaths) {}

  private get file(): string {
    return this.paths.activityFile;
  }

  async append(
    input: Omit<ActivityEntry, 'id' | 'at'> & { id?: string; at?: string },
  ): Promise<ActivityEntry> {
    const entry: ActivityEntry = {
      id: input.id ?? `act_${Date.now()}_${crypto.randomBytes(3).toString('hex')}`,
      at: input.at ?? new Date().toISOString(),
      actor: input.actor,
      channel: input.channel,
      action: input.action,
      summary: input.summary,
      ...(input.revertedEntryId ? { revertedEntryId: input.revertedEntryId } : {}),
      ...(input.gitAnchors?.length ? { gitAnchors: input.gitAnchors } : {}),
      ...(input.items?.length ? { items: input.items } : {}),
    };

    await fs.mkdir(path.dirname(this.file), { recursive: true });
    await fs.appendFile(this.file, `${JSON.stringify(entry)}\n`, 'utf8');
    return entry;
  }

  async readAll(): Promise<ActivityEntry[]> {
    try {
      const raw = await fs.readFile(this.file, 'utf8');
      const entries: ActivityEntry[] = [];
      for (const line of raw.split(/\r?\n/)) {
        const trimmed = line.trim();
        if (!trimmed) continue;
        try {
          const parsed = JSON.parse(trimmed) as ActivityEntry;
          if (parsed && typeof parsed.id === 'string' && typeof parsed.action === 'string') {
            entries.push(parsed);
          }
        } catch {
          // 跳过损坏行，保证其余日志可读
        }
      }
      return entries;
    } catch {
      return [];
    }
  }

  async list(
    options: ActivityListOptions = {},
  ): Promise<{ items: ActivityEntry[]; total: number }> {
    let entries = await this.readAll();
    entries = entries.reverse(); // 最新在前

    if (options.actor) {
      entries = entries.filter((e) => e.actor === options.actor);
    }
    if (options.action) {
      entries = entries.filter((e) => e.action === options.action);
    }
    if (options.target) {
      const q = options.target.toLowerCase();
      entries = entries.filter(
        (e) =>
          e.summary.toLowerCase().includes(q) ||
          (e.items ?? []).some((item) => item.target.toLowerCase().includes(q)),
      );
    }

    const total = entries.length;
    const limit = options.limit && options.limit > 0 ? options.limit : 50;
    return {
      items: entries.slice(0, limit),
      total,
    };
  }

  async get(id: string): Promise<ActivityEntry | undefined> {
    const entries = await this.readAll();
    return entries.find((e) => e.id === id);
  }
}
