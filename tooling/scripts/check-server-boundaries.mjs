#!/usr/bin/env node
/**
 * Checks server Cargo workspace dependency whitelist, single-binary constraint,
 * dev-dependency isolation, and HTTP/MCP/CLI protocol entry boundaries.
 *
 * Usage:
 *   node tooling/scripts/check-server-boundaries.mjs           # check registered crates
 *   node tooling/scripts/check-server-boundaries.mjs --strict  # strict mode
 */
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '../..');
const serverDir = path.join(repoRoot, 'server');
const strict = process.argv.includes('--strict');

const TARGET_ALLOWED_DEPS = {
  'codial-shared': [],
  'codial-engine': ['codial-shared'],
  'codial-found': ['codial-shared'],
  'codial-classifier': ['codial-shared', 'codial-engine'],
  'codial-agent': ['codial-shared'],
  'codial-spec': ['codial-shared'],
  'codial-ui': ['codial-shared'],
  'codial-app': ['codial-shared', 'codial-found', 'codial-classifier', 'codial-agent', 'codial-spec', 'codial-ui'],
};

const LEGACY_CRATES = new Set(['codial-domain', 'codial-application', 'codial-infra']);

const raw = execFileSync(
  'cargo',
  ['metadata', '--format-version', '1', '--no-deps', '--manifest-path', path.join(serverDir, 'Cargo.toml')],
  { cwd: serverDir, encoding: 'utf8' },
);
const meta = JSON.parse(raw);
const workspaceNames = new Set(meta.packages.map((p) => p.name));
const errors = [];

// 1. Check single binary target (`codial` in `codial-app`)
const binTargets = [];
for (const pkg of meta.packages) {
  for (const t of pkg.targets) {
    if (t.kind.includes('bin')) {
      binTargets.push(`${pkg.name}:${t.name}`);
    }
  }
}
if (binTargets.length !== 1 || binTargets[0] !== 'codial-app:codial') {
  errors.push(`Expected single binary target codial-app:codial, found: [${binTargets.join(', ')}]`);
}

// 2. Strict mode: exact 7 target crates
if (strict) {
  for (const name of workspaceNames) {
    if (!Object.hasOwn(TARGET_ALLOWED_DEPS, name)) errors.push('Unexpected workspace member: ' + name);
  }
  for (const legacy of LEGACY_CRATES) {
    if (workspaceNames.has(legacy)) {
      errors.push(`[strict] Legacy crate still in workspace: ${legacy}`);
    }
  }
  for (const expected of Object.keys(TARGET_ALLOWED_DEPS)) {
    if (!workspaceNames.has(expected)) {
      errors.push(`[strict] Missing target crate in workspace: ${expected}`);
    }
  }
}

// 3. Check direct workspace dependencies
for (const pkg of meta.packages) {
  const normalDeps = pkg.dependencies
    .filter((d) => d.kind !== 'dev' && workspaceNames.has(d.name))
    .map((d) => d.name);
  const devDeps = pkg.dependencies
    .filter((d) => d.kind === 'dev' && workspaceNames.has(d.name))
    .map((d) => d.name);

  if (pkg.name in TARGET_ALLOWED_DEPS) {
    const allowed = new Set(TARGET_ALLOWED_DEPS[pkg.name]);
    for (const dep of normalDeps) {
      // In transitional mode, codial-app may temporarily reference legacy crates
      if (!strict && LEGACY_CRATES.has(dep) && pkg.name === 'codial-app') {
        continue;
      }
      if (!allowed.has(dep)) {
        errors.push(`Disallowed normal dependency: ${pkg.name} -> ${dep}`);
      }
    }
  }

  // Tests must obey the same internal boundaries as production.
  if (pkg.name in TARGET_ALLOWED_DEPS) {
    const allowedDev = new Set(TARGET_ALLOWED_DEPS[pkg.name]);
    for (const dep of devDeps) {
      if (!allowedDev.has(dep)) {
        errors.push(`Disallowed dev-dependency: ${pkg.name} -> ${dep}`);
      }
    }
  }
}

// 4. Source-level protocol boundary check (http / mcp / cli must not cross-import)
function walkRs(dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walkRs(full));
    else if (entry.isFile() && entry.name.endsWith('.rs')) out.push(full);
  }
  return out;
}

const serverSrc = path.join(serverDir, 'app', 'src');
if (!fs.existsSync(path.join(serverSrc, 'main.rs'))) errors.push('Missing app/src/main.rs');
for (const file of walkRs(path.join(serverSrc, 'workflows'))) {
  const contents = fs.readFileSync(file, 'utf8');
  if (/\b(?:WorkspaceServices|LocalStore)\b|\b(?:SELECT|INSERT INTO|DELETE FROM|CREATE TABLE)\s/.test(contents)) {
    errors.push('Keep storage ownership in business modules: ' + path.relative(serverDir, file));
  }
}
const protocolRules = [
  { area: 'acp', dirs: [path.join(serverSrc, 'acp')], files: [], forbid: [] },
  { area: 'http', dirs: [path.join(serverSrc, 'http')], files: [path.join(serverSrc, 'http.rs')], forbid: ['crate::mcp', 'crate::cli'] },
  { area: 'mcp', dirs: [path.join(serverSrc, 'mcp')], files: [path.join(serverSrc, 'mcp.rs')], forbid: ['crate::http', 'crate::cli'] },
  { area: 'cli', dirs: [path.join(serverSrc, 'cli')], files: [path.join(serverSrc, 'cli.rs')], forbid: ['crate::http', 'crate::mcp'] },
];
for (const rule of protocolRules) {
  const files = [...rule.dirs.flatMap(walkRs), ...rule.files.filter((f) => fs.existsSync(f))];
  for (const file of files) {
    const text = fs.readFileSync(file, 'utf8');
    const rel = path.relative(repoRoot, file).replace(/\\/g, '/');
    for (const bad of [...rule.forbid, 'LocalSpecs', 'LocalKnowledge', '::sqlite::', '::sqlite_store', '::snapshot_store', '::storage::']) {
      if (text.includes(bad)) {
        const msg = `Protocol boundary violation in ${rel}: references ${bad}`;
        if (strict) errors.push(msg);
        else console.warn(`[warn][transitional] ${msg}`);
      }
    }
  }
}

if (errors.length > 0) {
  console.error('Server boundary check FAILED:');
  for (const err of errors) console.error(`  - ${err}`);
  process.exit(1);
}

console.log(
  `Server boundary check PASSED (${strict ? 'strict' : 'transitional'} mode, ${meta.packages.length} crates, bin=${binTargets[0]}).`,
);
