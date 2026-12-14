import type { Route } from '../../../ir/index.js';
import { parseParams, splitTopLevel, unwrapType } from './params.js';
import { collectAnnotations, parseStringArg, parseStringList } from './annotations.js';
import type { RawJavaMethod } from './types.js';

/**
 * ★★★ Java 路由抽取。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 它回答「哪些方法是 HTTP 入口」
 * ══════════════════════════════════════════════════════════════
 *
 * ★★★ v25：**Feign 客户端不是入口** ★★★
 *
 *   旧版有个致命漏洞：
 *
 *     @FeignClient(name = "collector")
 *     public interface CollectorClient {
 *       @GetMapping("/api/collect/services")
 *       Map<String, Object> services();
 *     }
 *
 *   `@GetMapping` 被当成了**入站路由** → `CollectorClient.services()`
 *   成了一个「入口 endpoint」 → 整个接口被判成入口层 ❌
 *
 *   ★ 但 Feign 的 `@GetMapping` 是**出站**契约：
 *     它描述「我调别人哪个地址」，不是「别人调我哪个地址」。
 *
 *   ★ 判据（**框架知识**）：
 *     方法所属的类型带 `@FeignClient` / `@HttpExchange`
 *     → 这些方法的 `@XxxMapping` 是出站契约 → **不生成入站路由**
 *
 * ★ 这条判据放在**路由生成这一层**最合适 ——
 *   因为错误的根源就是「把出站契约当入站路由」。
 */

/** ★ HTTP 方法映射注解 → HTTP 动词 */
const HTTP_METHOD_ANNOTATIONS: Record<string, Route['method']> = {
  GetMapping: 'GET',
  PostMapping: 'POST',
  PutMapping: 'PUT',
  DeleteMapping: 'DELETE',
  PatchMapping: 'PATCH',
};

/**
 * ★ 出站客户端的**类型级**注解。
 *
 * ★ 这些注解标在**接口/类**上，标在方法上的 `@GetMapping` 才是出站契约。
 */
const OUTBOUND_CLIENT_ANNOTATIONS = new Set([
  'FeignClient',
  'HttpExchange',
  'HttpClient',
  'RetrofitClient',
]);

/**
 * ★ 拼接路径 —— 类级前缀 + 方法级子路径。
 */
export function joinPath(base: string, sub: string): string {
  const b = (base ?? '').replace(/\/+$/, '');
  const s = (sub ?? '').replace(/^\/+/, '');
  if (!b) return `/${s}`;
  if (!s) return b;
  return `${b}/${s}`;
}

/**
 * ★★★ 判断一个 HTTP 注解代表哪个动词。
 */
export function httpMethodOf(annotation: string, args?: string): Route['method'] | undefined {
  const mapped = HTTP_METHOD_ANNOTATIONS[annotation];
  if (mapped) return mapped;
  // @RequestMapping(method = RequestMethod.GET)
  if (annotation === 'RequestMapping') {
    const m = /RequestMethod\.(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)/.exec(args ?? '');
    if (m) return m[1] as Route['method'];
  }
  return undefined;
}

/**
 * ★★★ 判断这个类型是不是**出站客户端** —— 它的 `@XxxMapping` 不是入站路由。
 *
 * ★ 判据走规则包 —— 因为「哪些注解代表出站客户端」是**框架知识**：
 *   Spring WebFlux 的 `@HttpExchange`、Feign 的 `@FeignClient` …
 *   加新框架时改规则包，不改内核。
 *
 * @param classAnnotations 类型上的注解名
 */
export function isOutboundClient(classAnnotations: string[]): boolean {
  return classAnnotations.some((a) => OUTBOUND_CLIENT_ANNOTATIONS.has(a));
}

/** Only value/path declare URLs. Names, headers and media types are not paths. */
export function mappingPaths(args = ''): string[] {
  const paths = splitTopLevel(args).find(arg => /^(?:(?:path|value)\s*=|["{])/.test(arg.trim()));
  if (!paths) return args.trim() && !args.includes('=') ? [] : [''];
  const value = paths.replace(/^\s*(?:path|value)\s*=\s*/, '').trim();
  const items = value.startsWith('{') ? splitTopLevel(value.slice(1, -1)) : [value];
  return [...new Set(items.filter(item => /^"[^"]*"$/.test(item.trim())).flatMap(parseStringList))];
}

function requestMethods(args = ''): Route['method'][] {
  const verbs = splitTopLevel(args).find(arg => /^method\s*=/.test(arg.trim()));
  return [...new Set(Array.from((verbs ?? '').matchAll(/\bRequestMethod\.(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\b/g),
    match => match[1] as Route['method']))];
}

/**
 * ★★★ 抽取路由。
 *
 * @param methods          已切出的方法
 * @param routeBase        类级 `@RequestMapping` 前缀
 * @param outboundClient   该类型是否是出站客户端（Feign 等）
 */
export function extractRoutes(
  methods: RawJavaMethod[],
  routeBase: string | string[] | undefined,
  outboundClient: boolean,
  classArgs?: string,
): Route[] {
  const routes: Route[] = [];

  // ★★★ v25：出站客户端的 `@GetMapping` 是**出站契约**，不生成入站路由 ★★★
  if (outboundClient) return routes;

  for (const raw of methods) {
    if (raw.isDeclaration) continue;

    // Keep only annotations attached to this signature, never the preceding method.
    const methodAnnotations = collectAnnotations(raw.annotationPrefix ?? raw.raw);
    const httpAnn = methodAnnotations.find(a => a.name === 'RequestMapping' || HTTP_METHOD_ANNOTATIONS[a.name]);
    if (!httpAnn) continue;
    const specific = HTTP_METHOD_ANNOTATIONS[httpAnn.name];
    const verbs = specific ? [specific] : requestMethods(httpAnn.args);
    const bases = Array.isArray(routeBase) ? routeBase : [routeBase ?? ''];
    const paths = mappingPaths(httpAnn.args);
    const params = parseParams(raw.params);
    const returnType = unwrapType(raw.returnType);

    const permAnn = methodAnnotations.find(
      (a) => a.name === 'RequirePermission' || a.name === 'RBACRequirePermission' ||
        a.name === 'PreAuthorize' || a.name === 'RequiresPermissions' || a.name === 'SaCheckPermission',
    );
    const permission = permAnn ? parseStringArg(permAnn.args ?? '') : undefined;
    const operation = methodAnnotations.find(a => a.name === 'Operation' || a.name === 'ApiOperation');
    const summary = operation?.args?.match(/(?:^|,)\s*(?:summary|value)\s*=\s*"([^"]+)"/)?.[1]
      ?? (operation?.name === 'ApiOperation' ? operation.args?.match(/^\s*"([^"]+)"/)?.[1] : undefined);

    for (const method of verbs.length ? verbs : requestMethods(classArgs)) {
      for (const base of bases) {
        for (const sub of paths) {
          const path = joinPath(base, sub);
          routes.push({ method, path, rawPath: path, handler: raw.name, params,
            returns: returnType, permission, stack: 'java', ...(summary && { meta: { summary } }) });
        }
      }
    }
  }

  return routes;
}
