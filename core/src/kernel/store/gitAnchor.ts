import { execFile } from 'node:child_process';
import fs from 'node:fs/promises';
import { promisify } from 'node:util';
import type { WorkspaceProject } from '../../model/index.js';
import { projectAbsPath } from './paths.js';

const execFileAsync = promisify(execFile);

export interface GitAnchor {
  projectId: string;
  remoteUrl?: string;
  branch?: string;
  commit?: string;
  dirty?: boolean;
  capturedAt: string;
}

async function runGit(cwd: string, args: string[]): Promise<string | undefined> {
  try {
    const { stdout } = await execFileAsync('git', args, {
      cwd,
      timeout: 2500,
      windowsHide: true,
    });
    const text = stdout.trim();
    return text || undefined;
  } catch {
    return undefined;
  }
}

/** 采集单个工程目录的只读 Git 状态坐标；非 Git 工程返回 undefined。 */
export async function captureProjectGitAnchor(
  projectId: string,
  projectDir: string,
): Promise<GitAnchor | undefined> {
  const stat = await fs.stat(projectDir).catch(() => null);
  if (!stat?.isDirectory()) return undefined;

  const commit = await runGit(projectDir, ['rev-parse', 'HEAD']);
  if (!commit) return undefined;

  const [branch, remoteUrl, porcelain] = await Promise.all([
    runGit(projectDir, ['rev-parse', '--abbrev-ref', 'HEAD']),
    runGit(projectDir, ['remote', 'get-url', 'origin']),
    runGit(projectDir, ['status', '--porcelain']),
  ]);

  return {
    projectId,
    remoteUrl,
    branch,
    commit,
    dirty: porcelain !== undefined && porcelain.length > 0,
    capturedAt: new Date().toISOString(),
  };
}

/** 并发采集工作区各工程的 Git 版本锚点。 */
export async function collectGitAnchors(
  workspaceRoot: string,
  projects: WorkspaceProject[],
): Promise<GitAnchor[]> {
  const results = await Promise.all(
    projects.map((p) => captureProjectGitAnchor(p.id, projectAbsPath(workspaceRoot, p.path))),
  );
  return results.filter((item): item is GitAnchor => Boolean(item));
}
