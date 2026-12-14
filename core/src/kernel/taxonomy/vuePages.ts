import { role, type CodeUnit } from '../ir/index.js';
import { resolveFrontendRef } from '../scan/core/links.js';

/** 路由按工程和源文件解析，避免同名页面跨目录串联。 */
export function vuePageIndex(units: CodeUnit[]) {
  const pages = new Map<string, CodeUnit>();
  for (const u of units) {
    if (u.stack === 'vue' && u.file.endsWith('.vue')) pages.set(u.projectId + ':' + u.file, u);
  }
  return (owner: CodeUnit, spec: string) => {
    const path = resolveFrontendRef(spec, owner.file);
    if (!path) return;
    const key = owner.projectId + ':' + path;
    return pages.get(key) ?? pages.get(key + '.vue') ?? pages.get(key + '/index.vue');
  };
}

/** 页面身份由路由确认。页面内部的 HTTP 方法仍可独立归入基础层。 */
export function classifyVuePages(units: CodeUnit[]) {
  const resolve = vuePageIndex(units);
  const routed = new Set<CodeUnit>();
  for (const owner of units) {
    if (owner.stack !== 'vue') continue;
    for (const route of owner.routes ?? []) {
      if (!route.component) continue;
      const page = resolve(owner, route.component);
      if (page) routed.add(page);
    }
  }
  for (const unit of units) {
    if (unit.stack !== 'vue') continue;
    if (unit.kind === 'store' && unit.fields?.length) {
      unit.role = role('data', 'fact');
      continue;
    }
    if (!unit.file.endsWith('.vue')) continue;
    if (routed.has(unit)) {
      unit.kind = 'view';
      unit.role = role('function', 'fact');
    } else if (unit.kind === 'component' && !unit.resourceUse?.direct &&
               !unit.methods?.some(m => unit.methodRoles?.[m.name]?.layer === 'function')) {
      unit.role = role('support', 'graph');
    }
  }
}
