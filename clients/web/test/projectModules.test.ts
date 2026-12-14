import { describe, expect, it } from 'vitest';
import type { Domain, FunctionalChain } from '../src/api/types';
import { projectModules } from '../src/components/projectModules';

function chain(projectId: string, id: string): FunctionalChain {
  return {
    projectId, id, label: id, stack: 'java', anchorKind: 'function', anchorUnitId: projectId + ':service',
    anchorFile: 'Orders.java', entries: [], foundations: [], tables: [], supportUnits: [],
    dataUnits: [], sourceChainIds: ['entry:' + id],
  };
}
const order: Domain = { id: 'orders', status: 'confirmed', members: [
  { unitId: 'a:service', file: 'Orders.java' }, { unitId: 'b:service', file: 'Orders.java' },
] };
const chains = [chain('a','create'), chain('a','cancel'), chain('b','pay')];

describe('工程业务模块', () => {
  it('splits a legacy module by project without duplicating any chains within the module', () => {
    const groups = projectModules(['a','b'], [order], chains, []);
    expect(groups.get('a')?.[0]?.chains.map(c => c.id)).toEqual(['create','cancel']);
    expect(groups.get('b')?.[0]?.chains.map(c => c.id)).toEqual(['pay']);
    expect(groups.get('a')?.[0]?.key).not.toBe(groups.get('b')?.[0]?.key);
  });
  it('uses explicit chain references before unit matching and keeps leftovers accessible', () => {
    const domain: Domain = { ...order, projectId: 'a', chainIds: [
      {chainId: 'entry:create', belong: 'primary'}, {chainId: 'create', belong: 'primary'},
      {chainId: 'pay', belong: 'secondary'},
    ] };
    const groups = projectModules(['a','b'], [domain], chains, []);
    expect(groups.get('a')?.map(g => g.chains.map(c => c.id))).toEqual([['create'],['cancel']]);
    expect(groups.get('b')?.[0]?.domain).toBeUndefined();
    expect(groups.get('b')?.[0]?.chains).toEqual([chains[2]]);
  });
  it('preserves empty proposals in their project only', () => {
    const groups = projectModules(['a','b'], [{ ...order, projectId:'a', status:'proposed', members:[] }], [], []);
    expect(groups.get('a')).toHaveLength(1);
    expect(groups.get('b')).toHaveLength(0);
  });
});
