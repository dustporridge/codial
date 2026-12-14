import type { Params, Result } from '../../engine/protocol/index.js';

export function matchRoutes({ requests, endpoints }: Params<'routes.match'>): Result<'routes.match'> {
  const index = new Map<string, number[]>();
  endpoints.forEach((key, i) => {
    let hits = index.get(key);
    if (!hits) index.set(key, hits = []);
    hits.push(i);
  });
  const pairs: Result<'routes.match'> = [];
  requests.forEach((key, i) => {
    for (const j of index.get(key) ?? []) pairs.push([i, j]);
  });
  return pairs;
}
