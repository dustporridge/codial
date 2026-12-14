import ts from 'typescript';
import type { Route } from '../../../ir/index.js';

/**
 * ★★★ 前端资源使用画像 —— 「这个前端单元往哪发起外部调用」。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 为什么前端也需要资源判据
 * ══════════════════════════════════════════════════════════════
 *
 * 前端的「基础设施」就是**往上游发请求的通道**：
 *
 *   shared/api/client.ts        → 创建 axios 实例   → 基础设施·远程
 *   shared/api/endpoints/pool.ts → 调 http.get/post → 基础设施·远程
 *   features/stock-pool/api.ts   → 调 http.post     → 基础设施·远程
 *
 * ★ 而「页面 / 组件 / store / composable」都是**功能层** ——
 *   它们有业务语义，是链路的实现部分。
 *
 * ★ 所以前端的判据是：
 *   **直接发出 HTTP 调用** → 基础设施·远程
 *   否则                → 功能层
 *
 * ★ 这解决了旧实现的一个硬伤：`kindFromPath` 只认 `/api.ts$`，
 *   于是 `agentApi.ts` / `httpClient.ts` / `endpoints/pool.ts` 全部漏判。
 */

/** 前端 HTTP 调用形态。 */
const HTTP_CALL_PATTERNS: RegExp[] = [
  // axios 实例方法：`http.get(...)` / `client.post(...)`
  /\b(?:http|axios|client|api|request|instance)\s*\.\s*(get|post|put|delete|patch|head|options|request)\s*\(/i,
  // fetch：`fetch('/api/x')`
  /\bfetch\s*\(/,
  // axios 函数式：`axios('/api/x')` / `axios.get('/api/x')`
  /\baxios\s*(?:\.\s*(?:get|post|put|delete|patch|request)\s*)?\(/,
  // 其它 HTTP 客户端：`ky` / `superagent` / `ofetch` / `got`
  /\b(?:ky|got|superagent|ofetch|wretch)\s*\.\s*(get|post|put|delete|patch)\s*\(/,
];

/**
 * ★ 判定一个前端文件**是否直接发出 HTTP 调用**。
 *
 * @returns true = 基础设施·远程；false = 功能层候选
 */
export function hasHttpCall(source: string): boolean {
  if (!source) return false;
  return HTTP_CALL_PATTERNS.some((re) => re.test(source));
}

/**
 * ★ 判定一个前端文件**是否只是类型定义**（无任何运行时逻辑）。
 *
 * ★ 这类文件（`types.ts` / `interfaces.ts`）是**数据体**，不是功能层。
 */
export function isTypeOnlyModule(source: string): boolean {
  if (!source) return false;

  // ★ 有任何函数/类/常量实现 → 不是纯类型文件
  const hasImplementation =
    /\bfunction\s+\w+/.test(source) ||
    /\b(?:const|let|var)\s+\w+\s*=\s*(?:async\s*)?\(/.test(source) ||
    /\bclass\s+\w+/.test(source) ||
    /\bexport\s+(?:const|function|class)\s+\w+/.test(source);
  if (hasImplementation) return false;

  // ★ 有类型定义 → 是类型文件
  return /\b(?:interface|type|enum)\s+\w+/.test(source);
}

/**
 * ★★★ Next.js App Router 的「路由处理器」—— **文件即路由**。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 这是 Next.js 的特殊形态：不需要路由表，文件路径就是路由
 * ══════════════════════════════════════════════════════════════
 *
 *   app/api/notes/route.ts     → 导出 GET / POST / PUT / DELETE → **入口**
 *   app/about/page.tsx         → 导出 default 组件            → 界面
 *
 * ★ 判据是**导出的函数名**（HTTP 方法名）—— 这是语法级事实：
 *
 *   export async function GET() { ... }
 *   export const POST = async (req: Request) => { ... }
 *
 * ★ 注意：Next.js 的 API route 也叫「route.ts」，
 *   但它和「前端页面路由」是**不同的东西** ——
 *   它对外暴露 HTTP 接口，所以是**入口层**，不是功能层。
 */
export function isNextRouteHandler(source: string): boolean {
  if (!source) return false;
  // ★ 导出 HTTP 方法名的函数
  const exportFn = /export\s+(?:async\s+)?function\s+(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\b/;
  if (exportFn.test(source)) return true;
  // ★ 导出常量形式：`export const GET = async () => {}`
  const exportConst = /export\s+const\s+(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\s*=/;
  return exportConst.test(source);
}

/**
 * ★ 抽 Next.js 路由处理器里的 HTTP 方法。
 */
export function nextRouteHandlerMethods(source: string): string[] {
  const out = new Set<string>();
  for (const m of source.matchAll(
    /export\s+(?:async\s+)?function\s+(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\b/g,
  )) {
    out.add(m[1]!);
  }
  for (const m of source.matchAll(
    /export\s+const\s+(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\s*=/g,
  )) {
    out.add(m[1]!);
  }
  return [...out];
}

/**
 * ★ 判定一个前端文件**是否 import 了第三方 SDK**。
 *
 * ★ 第三方 SDK = 基础设施·sdk（不直接发请求，但是外部依赖）。
 *
 * ★ 判据：**import 了一个不在项目内的包** ——
 *   `@/xxx` / `~/xxx` / `./xxx` / `../xxx` 都是项目内的。
 */
export function hasExternalSdkImport(source: string): boolean {
  if (!source) return false;
  const importRe = /^\s*import\s+(?:[\w*{}\s,]+\s+from\s+)?['"]([^'"]+)['"]/gm;
  let m: RegExpExecArray | null;
  while ((m = importRe.exec(source))) {
    const spec = m[1] ?? '';
    // ★ 项目内的路径 → 跳过
    if (spec.startsWith('.') || spec.startsWith('@/') || spec.startsWith('~/')) continue;
    // ★ Node 内置 → 跳过
    if (spec.startsWith('node:')) continue;
    return true;
  }
  return false;
}

/**
 * ★ 前端路由解析 —— 技术栈无关的「路由表」抽取。
 *
 * ══════════════════════════════════════════════════════════════
 * 为什么单独一个文件
 * ══════════════════════════════════════════════════════════════
 *
 * 前端的核心抓手是**路由**。但各家框架的路由写法差别很大：
 *
 *   Vue Router 4 : { path: '/agent', component: () => import('@/views/Agent.vue') }
 *   React Router : createBrowserRouter([{ path: '/agent', element: <Agent/> }])
 *   React JSX    : <Route path="/agent" element={<Agent/>} />
 *   Angular      : { path: 'agent', component: AgentComponent }
 *   Nuxt         : pages/agent.vue（文件即路由）
 *
 * ★ 但**语义完全一样**：`path` + `组件`。
 * 所以这里只做「抽出 (path, 组件, 元信息)」这一件事，
 * 具体语法由各框架 adapter 调用对应的解析函数。
 */

/** 抽出来的一条路由（框架无关）。 */
export interface ParsedRoute {
  /** 路径（原始，可能带 :param） */
  path: string;
  /** 组件标识（import 路径 / 组件名） */
  component?: string;
  /** 嵌套子路由 */
  children: ParsedRoute[];
  /** 元信息（title / name / meta） */
  meta: Record<string, string>;
  /** HTTP 方法 —— 前端路由没有，GET */
  method: string;
}

/**
 * Vue Router 路由表解析。
 *
 * ★ 处理三种常见写法：
 *   1. `path: '/agent', component: () => import('@/views/Agent.vue')`
 *   2. `path: '/agent', component: AgentView`（已 import 的组件）
 *   3. `children: [{ path: 'detail', ... }]`（嵌套路由）
 *
 * ★ 组件可能是：
 *   - `() => import('@/features/agent/views/List.vue')`  ← 懒加载
 *   - `() => import('@/features/agent/views/List.vue').then(m => m.List)` ← 带 then
 *   - `AgentView` ← 直接引用
 */
export function parseVueRoutes(source: string): ParsedRoute[] {
  if (!source.includes('path') || !/\b(?:component|children)\b/.test(source)) return [];
  const file = ts.createSourceFile('router.ts', source, ts.ScriptTarget.Latest, true);
  const imports = new Map<string, string>();
  for (const stmt of file.statements) {
    if (!ts.isImportDeclaration(stmt) || !ts.isStringLiteral(stmt.moduleSpecifier)) continue;
    const name = stmt.importClause?.name;
    if (name) imports.set(name.text, stmt.moduleSpecifier.text);
  }
  function field(obj: ts.ObjectLiteralExpression, key: string) {
    for (const p of obj.properties) {
      if (ts.isPropertyAssignment(p) && (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name)) &&
          p.name.text === key) return p.initializer;
    }
    return undefined;
  }
  function read(obj: ts.ObjectLiteralExpression): ParsedRoute | undefined {
    const path = field(obj, 'path');
    if (!path || !ts.isStringLiteralLike(path)) return;
    const target = field(obj, 'component');
    const nested = field(obj, 'children');
    if (!target && !nested) return;
    const children: ParsedRoute[] = [];
    if (nested && ts.isArrayLiteralExpression(nested)) {
      for (const el of nested.elements) {
        const child = ts.isObjectLiteralExpression(el) && read(el);
        if (child) children.push(child);
      }
    }
    let component: string | undefined;
    if (target && ts.isIdentifier(target)) component = imports.get(target.text) ?? target.text;
    if (target && ts.isArrowFunction(target)) {
      let body = target.body;
      if (ts.isCallExpression(body) && ts.isPropertyAccessExpression(body.expression) &&
          body.expression.name.text === 'then') body = body.expression.expression;
      if (ts.isCallExpression(body) && body.expression.kind === ts.SyntaxKind.ImportKeyword) {
        const arg = body.arguments[0];
        if (arg && ts.isStringLiteralLike(arg)) component = arg.text;
      }
    }
    const meta: Record<string, string> = {};
    const info = field(obj, 'meta');
    if (info && ts.isObjectLiteralExpression(info)) {
      for (const p of info.properties) {
        if (ts.isPropertyAssignment(p) && ts.isIdentifier(p.name) && ts.isStringLiteralLike(p.initializer))
          meta[p.name.text] = p.initializer.text;
      }
    }
    const name = field(obj, 'name');
    if (name && ts.isStringLiteralLike(name)) meta.name = name.text;
    return { path: path.text, component, children, meta, method: 'GET' };
  }
  const routes: ParsedRoute[] = [];
  function visit(node: ts.Node): void {
    if (ts.isObjectLiteralExpression(node) && field(node, 'path')) {
      const route = read(node);
      if (route) routes.push(route);
      return;
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
  return routes;
}

/** 抽路由元信息。 */
function extractMeta(window: string): Record<string, string> {
  const meta: Record<string, string> = {};
  const metaBlock = /meta\s*:\s*\{([^}]*)\}/.exec(window);
  if (metaBlock) {
    for (const m of metaBlock[1]!.matchAll(/(\w+)\s*:\s*[`'"]([^`'"]*)[`'"]/g)) {
      meta[m[1]!] = m[2]!;
    }
  }
  const name = /name\s*:\s*[`'"]([^`'"]+)[`'"]/.exec(window);
  if (name) meta.name = name[1]!;
  const title = /title\s*:\s*[`'"]([^`'"]+)[`'"]/.exec(window);
  if (title) meta.title = title[1]!;
  return meta;
}

/** React Router 对象和 JSX 路由。 */
export function parseReactRoutes(source: string): ParsedRoute[] {
  const routes: ParsedRoute[] = [];

  // 1) element: <Xxx /> 或 element: Xxx
  const objRe =
    /path\s*:\s*[`'"]([^`'"]+)[`'"][\s\S]{0,300}?(?:element|Component)\s*:\s*(?:<([A-Za-z0-9_]+)|([A-Za-z][A-Za-z0-9_]*))/g;
  let m: RegExpExecArray | null;
  while ((m = objRe.exec(source))) {
    routes.push({
      path: m[1]!,
      component: m[2] ?? m[3],
      children: [],
      meta: extractMeta(source.slice(m.index, m.index + 400)),
      method: 'GET',
    });
  }

  // 2) <Route path="..." element={<Xxx/>} />
  const jsxRe =
    /<Route[^>]*?path\s*=\s*[`'"]([^`'"]+)[`'"][^>]*?(?:element|component)\s*=\s*\{?\s*<([A-Za-z0-9_]+)/g;
  while ((m = jsxRe.exec(source))) {
    if (routes.some((r) => r.path === m![1])) continue;
    routes.push({
      path: m[1]!,
      component: m[2],
      children: [],
      meta: {},
      method: 'GET',
    });
  }

  return routes;
}

/**
 * Angular Router 路由解析。
 *
 *   { path: 'agent', component: AgentComponent }
 *   { path: '', children: [...] }
 */
export function parseAngularRoutes(source: string): ParsedRoute[] {
  const routes: ParsedRoute[] = [];
  const re = /path\s*:\s*[`'"]([^`'"]*)[`'"][\s\S]{0,200}?component\s*:\s*([A-Z][A-Za-z0-9_]*)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(source))) {
    routes.push({
      path: m[1]!,
      component: m[2],
      children: [],
      meta: {},
      method: 'GET',
    });
  }
  return routes;
}

/**
 * ★ 把路由树拍平成「完整路径 → 组件」的列表。
 *
 *   嵌套路由的路径要拼接：`/agent` + `detail` → `/agent/detail`
 */
export function flattenRoutes(
  routes: ParsedRoute[],
  parentPath = '',
): { path: string; component?: string; meta: Record<string, string> }[] {
  const out: { path: string; component?: string; meta: Record<string, string> }[] = [];
  for (const route of routes) {
    const full = joinRoutePath(parentPath, route.path);
    if (route.component && !route.children.some(child => child.path === '')) {
      out.push({ path: full, component: route.component, meta: route.meta });
    }
    if (route.children.length) {
      out.push(...flattenRoutes(route.children, full));
    }
  }
  return out;
}

/** 拼路由路径。 */
export function joinRoutePath(parent: string, child: string): string {
  if (!child) return parent || '/';
  if (child.startsWith('/')) return child;
  const c = child.startsWith('/') ? child : `/${child}`;
  if (!parent || parent === '/') return c;
  return `${parent.replace(/\/$/, '')}${c}`;
}

/**
 * ★ 归一化前端路由路径 —— 让前端路由和后端接口能对上。
 *
 *   前端路由 `/agent/models`     → `/agent/models`
 *   后端接口 `/api/agent/models`  → `/api/agent/models`
 *
 *   ★ 前端路由**通常没有 /api 前缀**（那是 axios baseURL 加的），
 *     所以这里不做前缀剥离 —— 由 HTTP 匹配时做双向宽松匹配。
 */
export function normalizeFrontendPath(p: string): string {
  let s = p.trim().replace(/\{[^}]+\}/g, '{param}').replace(/:[^/]+/g, '{param}');
  s = s.replace(/\/{2,}/g, '/');
  if (!s.startsWith('/')) s = `/${s}`;
  if (s.length > 1 && s.endsWith('/')) s = s.slice(0, -1);
  return s;
}

/**
 * ★ 宽松匹配 —— 前端路由 vs 后端接口。
 *
 *   后端 `/api/agent/models` 与前端 `/agent/models` 应该匹配上。
 *   做法：把两边的段对齐，任一侧多出 `api` 前缀段就忽略它。
 */
/**
 * ★ 判断两条路由路径是否指向同一个功能点。
 *
 * 规则：
 *   1. 忽略首段 `api`（前端路径没有它，后端有）
 *   2. 路径参数归一化（`{id}` / `{param}` / `:id` 视为等价）
 */
export function routePathsMatch(a: string, b: string): boolean {
  if (a === b) return true;
  const sa = a.split('/').filter(Boolean);
  const sb = b.split('/').filter(Boolean);
  const ta = sa[0] === 'api' ? sa.slice(1) : sa;
  const tb = sb[0] === 'api' ? sb.slice(1) : sb;
  if (ta.length !== tb.length) return false;
  return ta.every((seg, i) => segmentsMatch(seg, tb[i]!));
}

/**
 * 单个路径段的等价判定 —— 参数段彼此等价。
 *
 *   `{id}` == `{param}` == `:id` == `*`
 */
function segmentsMatch(a: string, b: string): boolean {
  if (a === b) return true;
  return isParamSegment(a) && isParamSegment(b);
}

/** 是否是路径参数段。 */
function isParamSegment(seg: string): boolean {
  if (seg.startsWith('{') && seg.endsWith('}')) return true;
  if (seg.startsWith(':')) return true;
  if (seg === '*' || seg === '**') return true;
  return false;
}

/**
 * ★ 把组件标识解析成工程内的相对文件路径。
 *
 *   '@/features/agent/views/List.vue'  → 'src/features/agent/views/List.vue'
 *   './List.vue'                       → 'List.vue'
 */
export function resolveComponentPath(
  component: string,
  aliases: Record<string, string>,
): string | undefined {
  if (!component) return undefined;
  // 1) 别名（@/ → src/）
  let p = component;
  for (const [alias, target] of Object.entries(aliases)) {
    if (p.startsWith(alias)) {
      p = `${target}${p.slice(alias.length)}`;
      break;
    }
  }
  return p.replace(/^\.\//, '');
}

/**
 * ★ 抽 import 映射 —— 别名 → 真实目录。
 *
 *   `import ... from '@/components'` → { '@': 'src/' }
 *   认 `@/` → `src/`、`~/` → `src/`、`@components/` → `src/components/`。
 */
export function extractPathAliases(source: string): Record<string, string> {
  const aliases: Record<string, string> = { '@': 'src/', '~': 'src/' };
  for (const m of source.matchAll(/from\s+[`'"]([^`'"]+)["'`]/g)) {
    const spec = m[1]!;
    const aliasMatch = /^(@[^/]+)\//.exec(spec);
    if (aliasMatch) {
      const alias = aliasMatch[1]!;
      if (!(alias in aliases)) aliases[alias] = 'src/';
    }
  }
  return aliases;
}

export function vueTemplateBody(source: string): string {
  // 插槽和条件块也会使用 template，第一处结束标签通常属于内层。
  const markup = source.replace(/<(script|style)\b[^>]*>[\s\S]*?<\/\1\s*>/gi, '')
    .replace(/<!--[\s\S]*?-->/g, '');
  return markup.match(/<template\b[^>]*>([\s\S]*)<\/template\s*>/i)?.[1] ?? markup;
}

export function extractTemplateComponents(source: string): string[] {
  const out = new Set<string>();
  const body = vueTemplateBody(source);
  for (const m of body.matchAll(/<([A-Z][\w]*|[a-z][\w]*(?:-[\w]+)+)(?=[\s/>])/g)) {
    out.add(m[1]!.replace(/(?:^|-)([a-z])/g, (_, c: string) => c.toUpperCase()));
  }
  return [...out];
}

/**
 * ★ 抽文件里的 import 语句 → 本地组件路径。
 *
 *   `import AgentTable from '@/features/agent/components/AgentTable.vue'`
 *   → { 'AgentTable': 'src/features/agent/components/AgentTable.vue' }
 */
export function extractLocalImports(source: string): Record<string, string> {
  const out: Record<string, string> = {};
  const re =
    /import\s+(?:([A-Za-z_$][\w$]*)\s*,?\s*\{[^}]*\}|\*\s+as\s+([A-Za-z_$][\w$]*)|([A-Za-z_$][\w$]*))\s+from\s+[`'"]([^`'"']+)[`'"]/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(source))) {
    const name = m[1] ?? m[2] ?? m[3];
    const spec = m[4]!;
    if (!name) continue;
    // 只关心本地路径（相对路径或别名开头）
    if (!spec.startsWith('.') && !spec.startsWith('@') && !spec.startsWith('~')) continue;
    out[name] = spec;
  }
  return out;
}

/** 归一化出站 API 调用路径。 */
export function normalizeApiPath(path: string): string {
  let s = path.trim().replace(/\$\{[^}]+\}/g, '{param}').replace(/:[\w]+/g, '{param}');
  s = s.replace(/\/{2,}/g, '/');
  if (!s.startsWith('/')) s = `/${s}`;
  if (s.length > 1 && s.endsWith('/')) s = s.slice(0, -1);
  return s;
}

/** 出站调用 → Route（前端 api.ts 的 routes 字段）。 */
export function outboundRoutes(source: string): Route[] {
  const routes: Route[] = [];
  if (source.includes('fetch')) {
    const scripts = [...source.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/gi)];
    const root = ts.createSourceFile('requests.ts', scripts.length ? scripts.map(m => m[1]).join('\n') : source,
      ts.ScriptTarget.Latest, true);
    function visit(node: ts.Node): void {
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === 'fetch') {
        const [url, options] = node.arguments;
        let method = 'GET';
        if (options) {
          if (!ts.isObjectLiteralExpression(options)) return;
          for (const p of options.properties) {
            if (ts.isSpreadAssignment(p) || !p.name || ts.isComputedPropertyName(p.name)) return;
            if (p.name.getText().replace(/['"]/g, '') !== 'method') continue;
            if (!ts.isPropertyAssignment(p) || !ts.isStringLiteralLike(p.initializer)) return;
            method = p.initializer.text.toUpperCase();
          }
        }
        if (url && (ts.isStringLiteralLike(url) || ts.isTemplateExpression(url)) &&
            /^(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)$/.test(method)) {
          const rawPath = url.getText().slice(1, -1);
          routes.push({ method: method as Route['method'], path: normalizeApiPath(rawPath),
            rawPath, handler: 'frontend:api-call', stack: 'frontend' });
        }
      }
      ts.forEachChild(node, visit);
    }
    visit(root);
  }
  const re =
    /http\.(get|post|put|delete|patch)\s*<\s*[^>]*>\s*\(\s*[`'"]([^`'"]+)[`'"]|\.http\.(get|post|put|delete|patch)\s*\(\s*[`'"]([^`'"]+)[`'"]/g;
  const simple = /\.(get|post|put|delete|patch)\s*\(\s*[`'"]([^`'"]+)[`'"]/g;

  let m: RegExpExecArray | null;
  while ((m = simple.exec(source))) {
    const methodRaw = (m[1] ?? '').toUpperCase();
    const path = m[2] ?? '';
    if (!['GET', 'POST', 'PUT', 'DELETE', 'PATCH'].includes(methodRaw)) continue;
    const context = source.slice(Math.max(0, m.index - 20), m.index);
    if (!/http|request|client|axios/i.test(context)) continue;
    routes.push({
      method: methodRaw as Route['method'],
      path: normalizeApiPath(path),
      rawPath: path,
      handler: 'frontend:api-call',
      stack: 'frontend',
    });
  }

  re.lastIndex = 0;
  while ((m = re.exec(source))) {
    const method = (m[1] ?? m[3] ?? '').toUpperCase();
    const path = m[2] ?? m[4] ?? '';
    if (!['GET', 'POST', 'PUT', 'DELETE', 'PATCH'].includes(method)) continue;
    const normalized = normalizeApiPath(path);
    if (!routes.some((r) => r.path === normalized && r.method === method)) {
      routes.push({
        method: method as Route['method'],
        path: normalized,
        rawPath: path,
        handler: 'frontend:api-call',
        stack: 'frontend',
      });
    }
  }
  return routes;
}
