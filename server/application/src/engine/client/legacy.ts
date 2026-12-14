import { stat } from 'node:fs/promises';
import { version, type AnalysisEngine, type Operation, type Params, type Result } from '../protocol/index.js';
import { matchRoutes } from '../../analysis/graph/routeIndex.js';

async function fingerprints({ files }: Params<'files.fingerprints'>) {
  const result: Result<'files.fingerprints'> = [];
  for (let i = 0; i < files.length; i += 32) {
    result.push(...await Promise.all(files.slice(i, i + 32).map(async file => {
      try {
        const value = await stat(file, { bigint: true });
        return value.mtimeMs < 0n ? null : `${value.mtimeMs}:${value.size}`;
      } catch { return null; }
    })));
  }
  return result;
}

export class LegacyEngine implements AnalysisEngine {
  async request<K extends Operation>(method: K, params: Params<K>): Promise<Result<K>> {
    switch (method) {
      case 'engine.initialize': return { version } as Result<K>;
      case 'routes.match': return matchRoutes(params as Params<'routes.match'>) as Result<K>;
      case 'files.fingerprints': return await fingerprints(params as Params<'files.fingerprints'>) as Result<K>;
      default: throw new Error('Unknown analysis method ' + method);
    }
  }
  close() {}
}
