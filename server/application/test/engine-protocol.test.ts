import { expect, it } from 'vitest';
import { EngineProcess } from '../src/engine/process/index.js';
import { LegacyEngine } from '../src/engine/client/legacy.js';
import { openEngine } from '../src/engine/client/index.js';

it('进程协议匹配响应 ID，拒绝版本不兼容的响应', async () => {
  const engine = new EngineProcess(process.execPath, ['-e', `
    require('node:readline').createInterface({input:process.stdin}).on('line', line => {
      const {id,method} = JSON.parse(line);
      const result = method === 'routes.match' ? [[0,1]] : {version: 2};
      setTimeout(() => console.log(JSON.stringify({jsonrpc:'2.0',id,result})), id === 1 ? 40 : 1);
    })
  `]);
  try {
    const routes = engine.request('routes.match', { requests: ['a'], endpoints: ['b','a'] });
    await expect(engine.request('engine.initialize', {})).rejects.toThrow();
    expect(await routes).toEqual([[0, 1]]);
  } finally { engine.close(); }
});

it('超时后结束进程，并拒绝后续调用', async () => {
  const engine = new EngineProcess(process.execPath, ['-e', 'process.stdin.resume()'], 100);
  await expect(engine.request('engine.initialize', {})).rejects.toThrow('超时');
  await expect(engine.request('engine.initialize', {})).rejects.toThrow('超时');
});

it('同路径不同方法、重复命中和缺失文件保持稳定结果', async () => {
  const engine = await openEngine();
  const reference = new LegacyEngine();
  try {
    const params = { requests: ['POST /订单','GET /订单'], endpoints: ['GET /订单','GET /订单'] };
    const files = { files: [process.execPath, process.execPath + '.missing'] };
    expect(await engine.request('routes.match', params)).toEqual([[1, 0], [1, 1]]);
    expect(await engine.request('files.fingerprints', files)).toEqual(
      await reference.request('files.fingerprints', files));
  } finally { engine.close(); }
});
