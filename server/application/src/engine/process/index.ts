import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import { createInterface } from 'node:readline';
import { methods, type AnalysisEngine, type Operation, type Params, type Result } from '../protocol/index.js';

interface Pending {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  timer: NodeJS.Timeout;
}

/** One child per analysis job. Only protocol messages go to stdout. */
export class EngineProcess implements AnalysisEngine {
  private readonly child: ChildProcessWithoutNullStreams;
  private readonly pending = new Map<number, Pending>();
  private sequence = 0;
  private failure?: Error;

  constructor(file: string, args: string[] = [], private readonly timeout = 60_000) {
    const child = this.child = spawn(file, args, { stdio: 'pipe', windowsHide: true });
    let diagnostics = '';
    child.stderr.on('data', data => { diagnostics = (diagnostics + data).slice(-2048); });
    child.on('error', error => this.close(error));
    child.stdin.on('error', error => this.close(error));
    child.stdout.on('error', error => this.close(error));
    child.on('close', code => this.close(new Error(`分析引擎退出 (${code}) ${diagnostics}`)));
    createInterface({ input: child.stdout, crlfDelay: Infinity }).on('line', line => {
      try {
        const message = JSON.parse(line);
        const entry = this.pending.get(message.id);
        if (message.jsonrpc !== '2.0' || !entry) throw new Error('无效的引擎响应');
        this.pending.delete(message.id);
        clearTimeout(entry.timer);
        if (message.error) entry.reject(new Error(message.error.message));
        else entry.resolve(message.result);
      } catch (error) {
        this.close(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  async request<K extends Operation>(method: K, params: Params<K>): Promise<Result<K>> {
    if (this.failure) throw this.failure;
    const id = ++this.sequence;
    const payload = JSON.stringify({ jsonrpc: '2.0', id, method, params });
    const result = await new Promise<unknown>((resolve, reject) => {
      const timer = setTimeout(() => this.close(new Error(`引擎请求超时 ${method}`)), this.timeout);
      this.pending.set(id, { resolve, reject, timer });
      this.child.stdin.write(payload + '\n');
    });
    return methods[method].result.parse(result) as Result<K>;
  }

  close(reason = new Error('分析任务已结束')) {
    if (this.failure) return;
    this.failure = reason;
    for (const entry of this.pending.values()) {
      clearTimeout(entry.timer);
      entry.reject(reason);
    }
    this.pending.clear();
    this.child.stdin.end();
    if (this.child.exitCode === null) this.child.kill();
  }
}
