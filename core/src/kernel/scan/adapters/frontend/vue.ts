import type { CodeUnit, FieldSig, StructuralSignals } from '../../../ir/index.js';
import { unknownRole } from '../../../ir/index.js';
import { createProfileContext } from '../../../taxonomy/profiles/index.js';
import {
  classifyUnitByResourceSignals,
  classifyUnitStructure,
} from '../../../taxonomy/structure.js';
import { detectIoImports } from '../../../taxonomy/architecture.js';
import {
  inferModuleCandidates,
  unitId,
  type RawEntry,
  type StackAdapter,
} from '../../core/adapter.js';
import { frontendMethods } from './methods.js';
import {
  extractLocalImports,
  extractTemplateComponents,
  flattenRoutes,
  hasExternalSdkImport,
  hasHttpCall,
  isTypeOnlyModule,
  normalizeFrontendPath,
  outboundRoutes,
  parseVueRoutes,
} from './shared.js';

/**
 * Vue 适配器（Phase 0：正则版）。
 *
 * ★★ 与 v1 的根本区别：
 *   v1 —— 只扫**出站** API 调用（api.ts 里 http.get('/x')），
 *        把 router 文件当 'config'，前端**根本没有「路由」这个概念**。
 *   v2 —— ★ 抽**入站路由**（router 文件里的 route 定义），
 *        路由成为分类的主抓手；出站调用退化为「链路末端的出边」。
 *
 * ★ 入口抽象 —— 本技术栈的「入口」= 一个前端路由（path + 组件）。
 */

/** Vue 适配器。 */
export const vueAdapter: StackAdapter = {
  stack: 'vue',
  label: 'Vue',
  /**
   * ★★★ Vue 认哪些文件 —— **排除 Next.js / React 专属形态** ★★★
   *
   * 踩过的坑：Vue 的 `matches` 原本覆盖**所有** `.ts`，
   * 于是混合工程（Vue + React/Next）里的 React 文件被 Vue 抢走：
   *
   *   examples/d1/app/api/notes/route.ts  →  被判成 Vue 的 api 层
   *   （实际它是 Next.js 的路由处理器 → 入口层）
   *
   * ★ 判据：**Next.js App Router 的文件约定** ——
   *   app 目录下的 route.ts   → 路由处理器（React 专属）
   *   app 目录下的 page.tsx   → 页面（React 专属）
   *
   * ★ 只排除这些**明确的 React 约定**，其余 `.ts` 仍归 Vue ——
   *   因为 Vue 项目的 `.ts` 才是主流情况。
   */
  matches: (file) => {
    if (file.endsWith('.vue')) return true;
    if (!/\.[jt]s$/.test(file)) return false;
    // ★ Next.js App Router —— 排除
    if (/(^|\/)app\/.*\/(route|page)\.(tsx?|jsx?)$/.test(file)) return false;
    if (/(^|\/)app\/(route|page)\.(tsx?|jsx?)$/.test(file)) return false;
    return true;
  },
  scan(file, source, ctx): CodeUnit[] {
    const fqn = file.replace(/\.(vue|ts|js)$/, '');
    const isSfc = file.endsWith('.vue');
    const isComp = isVueComponentSource(source, isSfc);
    const enhanced = !ctx.profiles?.genericOnly && ctx.profiles?.enabled?.['vue-react'] !== false;
    const parsedRoutes = enhanced && !isSfc ? parseVueRoutes(source) : [];
    const hasRoutes = parsedRoutes.length > 0;
    const httpCall = hasHttpCall(source);
    const sdkImport = hasExternalSdkImport(source);
    const typeOnly = !isComp && isTypeOnlyModule(source);

    const kind = kindFromPath(file, source, { hasRoutes, httpCall, typeOnly, isComp });
    if (!kind) return [];

    const domain = /@domain\s+([\w-]+)/.exec(source.slice(0, 400))?.[1];
    const ioImports = detectIoImports(source, 'vue');

    const modifiers: string[] = [];
    if (hasRoutes) modifiers.push('route-entry');
    if (isComp) modifiers.push('vue-component');
    if (typeOnly) modifiers.push('type-only');

    const imports = [
      ...new Set([
        ...ioImports,
        ...[...source.matchAll(/^\s*import\s+(?:[\w*{}\s,]+\s+from\s+)?['"]([^'"]+)['"]/gm)].map(
          (m) => m[1]!,
        ),
      ]),
    ];

    const signals: StructuralSignals = {
      imports: imports.length ? imports : undefined,
      modifiers: modifiers.length ? modifiers : undefined,
      hasOnlyFieldsAndAccessors: typeOnly || undefined,
    };

    const unit: CodeUnit = {
      id: unitId(ctx.projectId, 'vue', fqn),
      projectId: ctx.projectId,
      stack: 'vue',
      role: unknownRole(),
      fqn,
      file,
      kind,
      belong: 'primary',
      moduleCandidates: inferModuleCandidates(file, ctx),
      domain,
      signals,
    };

    if (ioImports.length || httpCall || (sdkImport && kind === 'support')) {
      unit.resourceUse = {
        direct: httpCall ? 'remote' : sdkImport && kind === 'support' ? 'sdk' : undefined,
        ioImports: ioImports.length ? ioImports : undefined,
        evidence: [
          httpCall ? '直接发出 HTTP 调用' : undefined,
          sdkImport && kind === 'support' ? '直接导入外部 SDK' : undefined,
          ioImports.length ? `外部依赖：${ioImports.join(', ')}` : undefined,
        ].filter((e): e is string => Boolean(e)),
      };
    }

    // 出站调用（api 客户端）保留出边 routes 供跨端匹配
    if (kind === 'api' || (!hasRoutes && httpCall)) {
      const baseUrl = ctx.symbolTable?.baseUrl ?? resolveBaseUrl(source);
      const calls = outboundRoutes(source);
      if (calls.length) {
        unit.routes = calls.map((r) => ({
          ...r,
          path: joinBaseUrl(baseUrl, r.path),
          rawPath: joinBaseUrl(baseUrl, r.rawPath ?? r.path),
        }));
      }
    }

    const fields: FieldSig[] = [];
    const tsMethods = frontendMethods(file, source, ctx.profiles, fields);
    if (fields.length) unit.fields = fields;
    if (tsMethods.length) unit.methods = tsMethods;
    for (const method of tsMethods) {
      for (const req of method.signals?.requests ?? []) {
        req.path = joinBaseUrl(ctx.symbolTable?.baseUrl ?? resolveBaseUrl(source), req.path);
      }
    }

    if (kind === 'view' || file.includes('/router/')) {
      const permissions = [...source.matchAll(/permissions\s*:\s*\[([^\]]*)\]/g)].flatMap((m) =>
        [...(m[1] ?? '').matchAll(/'([^']+)'|"([^"]+)"/g)].map((p) => p[1] ?? p[2] ?? ''),
      );
      if (permissions.length) {
        unit.refs = permissions.map((p) => ({
          target: p,
          kind: 'config',
          note: 'required permission',
        }));
      }
    }

    const componentRefs = enhanced ? extractComponentRefs(file, source) : [];
    if (componentRefs.length) {
      unit.refs = [...(unit.refs ?? []), ...componentRefs];
    }

    if (hasRoutes) {
      const routeRefs = extractRouteComponentRefs(source);
      if (routeRefs.length) {
        unit.refs = [...(unit.refs ?? []), ...routeRefs];
      }
    }

    const profileCtx = createProfileContext(['vue'], ctx.profiles, [unit]);
    const sRole = classifyUnitStructure(unit, profileCtx);
    if (sRole) unit.role = sRole;
    const rRole = classifyUnitByResourceSignals(unit, profileCtx);
    if (rRole) unit.role = rRole;

    return [unit];
  },

  /**
   * ★ 抽入口 —— 路由文件里的每条路由定义。
   *
   *   `{ path: '/agent', component: () => import('@/views/Agent.vue') }`
   *   → Entry { role: 'route', label: '/agent', path: '/agent' }
   */
  findEntries(file, source, ctx): RawEntry[] {
    if (file.endsWith('.vue') || ctx.profiles?.genericOnly || ctx.profiles?.enabled?.['vue-react'] === false) return [];
    const parsed = parseVueRoutes(source);
    const flat = flattenRoutes(parsed);
    if (!flat.length) return [];

    const fqn = file.replace(/\.(vue|ts|js)$/, '');
    const ownerUnitId = unitId(ctx.projectId, 'vue', fqn);

    const entries: RawEntry[] = [];
    for (const route of flat) {
      const path = normalizeFrontendPath(route.path);
      entries.push({
        kind: 'frontend-route',
        label: path,
        path,
        method: 'GET',
        ownerUnitId,
        meta: route.meta,
        // ★ 页面组件 —— 让链路能从「路由」走到「界面层」
        component: route.component,
      });
    }
    return entries;
  },

  /**
   * ★ 旁挂识别 —— Vue 里少有，但 Pinia store / axios 实例算旁挂。
   */
  classifySatellite(file, source): 'cache' | 'util' | 'config' | 'mq' | 'other' | undefined {
    if (/\/stores?\//.test(file)) return undefined; // store 是链路的一环，不算旁挂
    if (/axios\.create/.test(source) && /client/.test(file)) return 'other';
    return undefined;
  },
};

/**
 * ★ 组件引用 —— 前端组件树的基础。
 *
 *   1. 模板里的组件标签  `<AgentTable />` → 找对应的 import
 *   2. import 的本地组件  `import X from '@/components/X.vue'`
 */
function extractComponentRefs(
  file: string,
  source: string,
): { target: string; kind: 'code'; note: string }[] {
  const imports = extractLocalImports(source);
  const refs: { target: string; kind: 'code'; note: string }[] = [];

  // 1) 模板标签 → import 名 → 路径
  if (file.endsWith('.vue')) {
    for (const tag of extractTemplateComponents(source)) {
      const spec = imports[tag];
      if (spec) {
        refs.push({
          target: spec,
          kind: 'code',
          note: `模板使用 <${tag}>`,
        });
      }
    }
  }

  // 2) 直接 import 的 .vue 组件
  for (const [name, spec] of Object.entries(imports)) {
    if (!/\.vue$/.test(spec)) continue;
    if (refs.some((r) => r.target === spec)) continue;
    refs.push({ target: spec, kind: 'code', note: `import ${name}` });
  }

  return refs;
}

/**
 * ★ 路由 → 页面组件的引用。
 *
 *   `{ path: '/x', component: () => import('@/features/x/X.vue') }`
 *   → ref { target: '@/features/x/X.vue' }
 *
 *   这是前端链路从「入口」走到「界面层」的那一跳。
 */
function extractRouteComponentRefs(
  source: string,
): { target: string; kind: 'code'; note: string }[] {
  const refs: { target: string; kind: 'code'; note: string }[] = [];
  const seen = new Set<string>();

  const push = (target: string, note: string) => {
    if (!target || seen.has(target)) return;
    seen.add(target);
    refs.push({ target, kind: 'code', note });
  };

  // 1) 动态 import —— `component: () => import('../../...')`
  const lazy =
    /component\s*:\s*(?:\(\s*\)\s*=>\s*)?import\s*\(\s*[`'"]([^`'"]+)[`'"]/g;
  let m: RegExpExecArray | null;
  while ((m = lazy.exec(source))) {
    push(m[1]!, '路由组件');
  }

  // 2) 直接组件标识 —— `component: FooView`
  //    需要配合 import 表还原成路径
  const imports = extractLocalImports(source);
  const direct = /component\s*:\s*([A-Z][A-Za-z0-9_]*)/g;
  while ((m = direct.exec(source))) {
    const spec = imports[m[1]!];
    if (spec) push(spec, '路由组件');
  }

  return refs;
}

/**
 * ★★★ 语义角色判定 —— **路由定义优先，资源调用其次**。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ v4 判定规则
 * ══════════════════════════════════════════════════════════════
 *
 *   1. **解析出了真实的 route 定义** → 入口层（★★ 语法级事实）
 *   2. **直接发出 HTTP 调用**        → 基础设施·远程（★★ 语法级事实）
 *   3. **纯类型文件**（只有 interface/type）→ 数据体
 *   4. **view / component / store / composable** → 功能层
 *   5. 目录约定兜底
 *
 * ══════════════════════════════════════════════════════════════
 * ★★★ 为什么「解析出 route」比「文件名像 router」可靠
 * ══════════════════════════════════════════════════════════════
 *
 * 旧判据：`/\/router\//.test(file)` —— **纯文件名猜测**。
 *   · 一个叫 `routes.ts` 的普通常量文件 → 误判成入口
 *   · 一个叫 `navigation.ts` 的真路由文件 → 漏判
 *
 * 新判据：**这个文件里真的解析出了 route 定义**（path + component）。
 *   → 这是语法级事实，与文件名无关 ✅
 *
 * ★ 同理，「api 层」也不再靠 `/api.ts$` 猜文件名，
 *   而是靠「**真的调了 http.get/post**」这个语法事实。
 */
function isVueComponentSource(source: string, isSfc: boolean): boolean {
  if (isSfc) return true;
  return /\bdefine(?:Props|Emits|Model|Expose|Options|Slots)\b/.test(source);
}

/**
 * ★★★ 基于语法与特征定位 Vue unit 的 `kind`（分层完全由 `taxonomy/` 计算）。
 */
function kindFromPath(
  file: string,
  source: string,
  hints: { hasRoutes: boolean; httpCall: boolean; typeOnly: boolean; isComp: boolean },
): CodeUnit['kind'] | undefined {
  if (hints.hasRoutes) return 'router';
  if (hints.isComp) return 'component';
  if (/\bdefineStore\s*\(/.test(source)) return 'store';
  if (hints.httpCall) return 'api';
  if (hints.typeOnly) return 'dto';
  if (/\/stores?\//.test(file)) return 'store';
  if (/\bexport\s+(?:async\s+)?(?:function|const)\s+use[A-Z]\w*/.test(source) || /\/composables?\//.test(file)) {
    return 'composable';
  }
  if (/\/router\//.test(file) || file.endsWith('/routes.ts')) return 'config';
  if (/\/shared\//.test(file)) return 'support';
  if (/\.[jt]s$/.test(file)) return 'support';
  return undefined;
}

/**
 * 解析 axios 实例的 baseURL。
 *
 * ★ 为什么需要：
 *   前端 api.ts 写的是**相对 baseURL 的路径**：
 *     `http.get('/agent/models')` + `baseURL: '/api'` → 实际请求 `/api/agent/models`
 *   后端 Controller 标的是 `@RequestMapping("/api/agent")` → `/api/agent/models`
 *   不拼 baseURL，两边永远对不上，跨端关联就断了。
 *
 * ★ 解析来源（按可靠性排序）：
 *   1. `axios.create({ baseURL: '/api' })`     ← 同文件
 *   2. `import http from '@/shared/api/client'` → 该文件里的 baseURL
 *   3. `VITE_API_BASE_URL` 环境变量引用
 */
function resolveBaseUrl(source: string): string {
  // 1 & 3：同文件的 axios.create
  const create = /axios\.create\s*\(\s*\{([\s\S]{0,400}?)\}/.exec(source);
  if (create) {
    const base = /baseURL\s*:\s*[`'"]([^`'"]*)[`'"]/.exec(create[1] ?? '')?.[1];
    if (base !== undefined) return base;
  }
  // 3：VITE_API_BASE_URL
  const env = /VITE_API_BASE_URL\s*=\s*[`'"]([^`'"]*)[`'"]/.exec(source)?.[1];
  if (env !== undefined) return env;
  return '';
}

/** 拼 baseURL + 路径。 */
function joinBaseUrl(base: string, path: string): string {
  if (!base) return path;
  const b = base.replace(/\/$/, '');
  if (!b) return path;
  if (path.startsWith(b)) return path; // 已经带前缀了
  return `${b}${path.startsWith('/') ? '' : '/'}${path}`;
}
