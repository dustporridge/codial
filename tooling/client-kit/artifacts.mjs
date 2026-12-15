import {createHash} from 'node:crypto';
import {copyFileSync,readFileSync,existsSync,mkdirSync,writeFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

export const artifactRoot = fileURLToPath(new URL('../../server/artifacts/', import.meta.url));
const serverRoot = fileURLToPath(new URL('../../server/', import.meta.url));
export const host = process.platform + '-' + process.arch;
export const binaryName = target => target.startsWith('win32-') ? 'codial.exe' : 'codial';
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
export const sha256 = file => digest(readFileSync(file));
// An explicit distribution directory is authoritative, including when incomplete.
export const inputs = () => process.env.CODIAL_SERVER_ARTIFACTS
  ? resolve(process.env.CODIAL_SERVER_ARTIFACTS) : undefined;
const localBinary = profile => resolve(serverRoot,process.env.CARGO_TARGET_DIR || 'target',profile,binaryName(host));

function compatible(meta, expected) {
  return !expected || (meta.apiVersion === expected.apiVersion && meta.openapiSha256 === expected.openapiSha256);
}

// Prefer an up-to-date local debug build. An explicitly selected profile must
// always match. A broken digest is an error even when another build exists.
export function developmentArtifact(root, target, expected, profile) {
  if (profile) return verify(root, profile, target, expected);
  const debugPath = !root && target === host ? localBinary('debug')
    : join(root || artifactRoot, 'debug', target, 'manifest.json');
  if (existsSync(debugPath)) {
    const debug = verify(root, 'debug', target);
    if (compatible(debug.meta, expected)) return debug;
    console.warn('[codial] Debug 服务端协议已过期，检查 Release 产物');
  }
  return verify(root, 'release', target, expected);
}

// Only the local host executable is queried. Imported distributions provide a
// schema and hashes, and never need to run on the packaging machine.
export function inspectLocal(profile, binary = localBinary(profile)) {
  if (!existsSync(binary)) {
    const flags = profile === 'release' ? ' --release' : '';
    throw new Error('缺少本机服务端 ' + binary + '。请在 server 目录执行 cargo build' + flags + ' --locked，或设置 CODIAL_SERVER_ARTIFACTS。');
  }
  const contract = JSON.parse(execFileSync(binary,['openapi'], {
    encoding:'utf8', maxBuffer:16*1024*1024, windowsHide:true,
  }));
  const schema = Buffer.from(JSON.stringify(contract,null,2)+'\n');
  const meta = {target:host, profile, version:contract.info.version,
    apiVersion:contract['x-codial-api-version'], sha256:sha256(binary), openapiSha256:digest(schema)};
  return {binary,meta,contract,schema};
}

export function writeArtifact(dir, artifact, install = copyFileSync) {
  const {binary,meta,schema} = artifact;
  mkdirSync(dir,{recursive:true});
  const dest = join(dir,binaryName(meta.target));
  install(binary,dest);
  if (sha256(dest) !== meta.sha256) throw new Error('复制期间服务端文件发生变化，请重新打包');
  writeFileSync(join(dir,'openapi.json'),schema);
  writeFileSync(join(dir,'manifest.json'),JSON.stringify(meta,null,2)+'\n');
}

export function verify(root,profile,target,expected) {
  if (!['debug','release'].includes(profile) || !/^(win32|darwin|linux)-(x64|arm64)$/.test(target)) {
    throw new Error('不支持的服务端平台或构建模式 ' + target + '/' + profile);
  }
  if (!root && target === host) {
    const local = inspectLocal(profile);
    if (!compatible(local.meta, expected)) {
      throw new Error('本机服务端与客户端 API 不匹配。请检查编译产物或重新生成 SDK。');
    }
    return local;
  }
  const dir = join(root || artifactRoot,profile,target);
  const manifest = join(dir,'manifest.json');
  const binary = join(dir,binaryName(target));
  const spec = join(dir,'openapi.json');
  if (![manifest,binary,spec].every(f=>existsSync(f))) {
    throw new Error('缺少服务端产物 ' + dir + '。请检查 CODIAL_SERVER_ARTIFACTS 和目标平台。');
  }
  const schema = readFileSync(spec);
  const meta = JSON.parse(readFileSync(manifest,'utf8'));
  if (meta.target!==target || meta.profile!==profile || meta.sha256!==sha256(binary) ||
      meta.openapiSha256!==digest(schema)) throw new Error('服务端平台、构建模式或文件校验失败 ' + dir);
  const contract = JSON.parse(schema.toString('utf8'));
  if (meta.version!==contract.info.version || meta.apiVersion!==contract['x-codial-api-version'] ||
      !compatible(meta, expected)) {
    throw new Error('服务端与客户端 API 不匹配。请核对版本或重新生成 SDK。');
  }
  return {meta,binary,schema,contract};
}
