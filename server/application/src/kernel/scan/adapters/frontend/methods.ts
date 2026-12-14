import ts from 'typescript';
import type { FieldSig, MethodCall, MethodSig } from '../../../ir/index.js';
import type { ProfileSelection } from '../../../taxonomy/profiles/index.js';
import { resolveFrontendRef } from '../../core/links.js';
import { hasHttpCall, outboundRoutes, vueTemplateBody } from './shared.js';

type Fn = ts.FunctionDeclaration | ts.MethodDeclaration | ts.ArrowFunction | ts.FunctionExpression;

function binding(fn: Fn): string | undefined {
  if (ts.isFunctionDeclaration(fn) || ts.isMethodDeclaration(fn)) return fn.name?.getText();
  const parent = fn.parent;
  if (ts.isVariableDeclaration(parent) || ts.isPropertyAssignment(parent) ||
      ts.isPropertyDeclaration(parent)) return parent.name.getText();
  return undefined;
}

/** Parse scripts only. Named nested functions own their calls, inline callbacks stay with the caller. */
export function frontendMethods(file: string, source: string, profiles?: ProfileSelection, vueFields?: FieldSig[]): MethodSig[] {
  const vue = file.endsWith('.vue');
  const events = new Map<string, string>();
  const enhanced = !profiles?.genericOnly && profiles?.enabled?.['vue-react'] !== false;
  const scripts = vue ? [...source.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script\s*>/gi)]
    .map(m => ({ text: m[2]!, file: /lang=['"]tsx['"]/.test(m[1]!) ? 's.tsx' : 's.ts' }))
    : [{ text: source, file }];
  if (vue && enhanced) {
    const template = vueTemplateBody(source);
    for (const m of template.matchAll(/\s(?:@|v-on:)([\w:-]+)(?:\.[\w-]+)*\s*=\s*["']\s*([\w$]+)\s*(?=["'(])/g)) {
      events.set(m[2]!, m[1]!);
    }
  }
  const methods: MethodSig[] = [];
  for (const script of scripts) {
    const root = ts.createSourceFile(script.file, script.text, ts.ScriptTarget.Latest, true);
    const imports = new Map<string, { fqn: string; exported?: string }>();
    for (const stmt of root.statements) {
      if (!ts.isImportDeclaration(stmt) || !ts.isStringLiteral(stmt.moduleSpecifier) ||
          stmt.importClause?.isTypeOnly) continue;
      const fqn = resolveFrontendRef(stmt.moduleSpecifier.text, file)?.replace(/\.(vue|[jt]sx?)$/, '');
      const bindings = stmt.importClause?.namedBindings;
      if (!bindings || !fqn) continue;
      if (ts.isNamespaceImport(bindings)) imports.set(bindings.name.text, { fqn });
      else for (const el of bindings.elements) {
        if (!el.isTypeOnly) imports.set(el.name.text, { fqn, exported: (el.propertyName ?? el.name).text });
      }
    }
    if (enhanced && vueFields) collectVueData(root, vueFields);
    const functions = new Map<Fn, string>();
    function collect(node: ts.Node): void {
      if (ts.isFunctionDeclaration(node) || ts.isMethodDeclaration(node) ||
          ts.isFunctionExpression(node) || ts.isArrowFunction(node)) {
        const name = binding(node);
        if (name && node.body) functions.set(node, name);
      }
      if (enhanced && ts.isJsxAttribute(node) && /^on[A-Z]/.test(node.name.getText()) &&
          node.initializer && ts.isJsxExpression(node.initializer)) {
        const expr = node.initializer.expression;
        if (expr && ts.isIdentifier(expr)) events.set(expr.text, node.name.getText());
      }
      ts.forEachChild(node, collect);
    }
    collect(root);
    const locals = new Set(functions.values());
    for (const [fn, name] of functions) {
      const calls = new Map<string, MethodCall>();
      let remote = false;
      let storage = false;
      function visit(node: ts.Node): void {
        if (functions.has(node as Fn)) return;
        if (ts.isCallExpression(node)) {
          const expr = node.expression;
          const member = ts.isPropertyAccessExpression(expr);
          if (member || ts.isIdentifier(expr)) {
            const target = member ? expr.name.text : expr.text;
            const owner = member ? expr.expression.getText() : undefined;
            const raw = expr.getText();
            if (hasHttpCall(raw + '(')) remote = true;
            if (/^(?:window\.)?(?:localStorage|sessionStorage)\.(?:getItem|setItem|removeItem|clear)$/.test(raw))
              storage = true;
            if (owner !== 'console' && !calls.has(raw)) {
              const shadowed = fn.parameters.some(p => p.name.getText() === (owner ?? target));
              const self = owner === 'this' || (!shadowed && !owner && locals.has(target));
              const imp = shadowed || self ? undefined : imports.get(owner ?? target);
              const binding = imp && (owner ? !imp.exported : imp.exported) ? imp : undefined;
              calls.set(raw, {
                target: binding?.exported ?? target, owner, raw,
                self: self || undefined, importFqn: binding?.fqn,
              });
            }
          }
        }
        ts.forEachChild(node, visit);
      }
      visit(fn.body!);
      const uiEvent = events.get(name);
      methods.push({
        name,
        params: fn.parameters.map(p => ({
          name: p.name.getText(), type: p.type?.getText() ?? 'any', default: p.initializer?.getText(),
        })),
        returns: fn.type?.getText(),
        async: !!fn.modifiers?.some(m => m.kind === ts.SyntaxKind.AsyncKeyword),
        calls: calls.size ? [...calls.values()] : undefined,
        signals: uiEvent || remote || storage
          ? { uiEvent,
              ...(remote ? { requests: outboundRoutes(fn.body!.getText()).map(({ method, path }) => ({ method, path })) } : {}),
              directResource: remote === storage ? undefined : remote ? 'remote' : 'storage' }
          : undefined,
      });
    }
  }
  return methods;
}

/** Vue 状态以字段挂到宿主上，不能让整个页面继承数据体角色。 */
function collectVueData(root: ts.SourceFile, fields: FieldSig[]) {
  const bindings = new Map<string, string>();
  for (const stmt of root.statements) {
    if (!ts.isImportDeclaration(stmt) || !ts.isStringLiteral(stmt.moduleSpecifier) ||
        stmt.importClause?.isTypeOnly) continue;
    const names = stmt.importClause?.namedBindings;
    if (!names || !ts.isNamedImports(names)) continue;
    for (const item of names.elements) {
      const name = (item.propertyName ?? item.name).text;
      if (!item.isTypeOnly && ((stmt.moduleSpecifier.text === 'vue' &&
          ['ref', 'shallowRef', 'reactive', 'computed'].includes(name)) ||
          (stmt.moduleSpecifier.text === 'pinia' && name === 'defineStore'))) {
        bindings.set(item.name.text, name);
      }
    }
  }
  function visit(node: ts.Node): void {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer &&
        ts.isCallExpression(node.initializer) && ts.isIdentifier(node.initializer.expression)) {
      const call = node.initializer;
      const name = bindings.get(call.expression.getText());
      if (name === 'defineStore') {
        const options = call.arguments[1];
        if (options && ts.isObjectLiteralExpression(options)) {
          for (const prop of options.properties) {
            if (!ts.isPropertyAssignment(prop) || prop.name.getText() !== 'state' ||
                !ts.isArrowFunction(prop.initializer)) continue;
            let body: ts.Node = prop.initializer.body;
            while (ts.isParenthesizedExpression(body)) body = body.expression;
            if (!ts.isObjectLiteralExpression(body)) continue;
            for (const f of body.properties) {
              if (ts.isPropertyAssignment(f)) fields.push({ name: f.name.getText(), type: 'unknown' });
            }
          }
        }
      } else if (name) {
        fields.push({ name: node.name.text, type: call.typeArguments?.[0]?.getText() ?? 'unknown' });
      }
    }
    ts.forEachChild(node, visit);
  }
  if (bindings.size) visit(root);
}
