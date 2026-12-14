import { expect, it } from 'vitest';
import { domainToPlanModule, planModuleToDomain, scopeProjectModules, type PlanModule } from '../src/analysis/planning/plan.js';

const orders: PlanModule = {
  id: 'api.orders', projectId: 'api', members: [], name: '订单',
  chainIds: [{ chainId: 'api:service#create', belong: 'secondary' }],
};

it('keeps scope and explicit assignments on both sides of the domain API', () => {
  expect(domainToPlanModule(planModuleToDomain(orders))).toMatchObject(orders);
});

it('keeps names reusable and prevents replacing another project’s ID', () => {
  const web = { ...orders, projectId: 'web', chainIds: [] };
  expect(() => scopeProjectModules([web], [orders])).toThrow(/跨工程/);
  expect(scopeProjectModules([{ ...web, id: 'web.orders' }], [orders])[0]?.projectId).toBe('web');
  expect(() => scopeProjectModules([orders, orders], [])).toThrow(/重复/);
});

it('infers a single member project and rejects mixed membership', () => {
  const members = [{unitId:'api:orders', file:'a', projectId:'api'}];
  expect(scopeProjectModules([{ id:'orders',members }], [])[0]?.projectId).toBe('api');
  expect(() => scopeProjectModules([{ ...orders, members: [...members, {
    unitId:'web:orders', file:'b', projectId:'web',
  }] }], [])).toThrow(/跨工程/);
});
