import {createHash} from 'node:crypto';
import {readFileSync,existsSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

export const artifactRoot = fileURLToPath(new URL('../../server/artifacts/', import.meta.url));
export const host = process.platform + '-' + process.arch;
export const binaryName = target => target.startsWith('win32-') ? 'codial.exe' : 'codial';
export const sha256 = file => createHash('sha256').update(readFileSync(file)).digest('hex');
export const inputs = () => resolve(process.env.CODIAL_SERVER_ARTIFACTS || artifactRoot);

export function verify(root,profile,target,expected) {
  if (!['debug','release'].includes(profile) || !/^(win32|darwin|linux)-(x64|arm64)$/.test(target)) {
    throw new Error('不支持的服务端平台或构建模式 ' + target + '/' + profile);
  }
  const dir = join(root,profile,target);
  const manifest = join(dir,'manifest.json');
  const binary = join(dir,binaryName(target));
  const schema = join(dir,'openapi.json');
  if (![manifest,binary,schema].every(f=>existsSync(f))) {
    const script = profile === 'debug' ? 'server:build' : 'server:release';
    throw new Error('缺少服务端产物 ' + dir + '。请在仓库根目录执行 npm run ' + script + '，或设置 CODIAL_SERVER_ARTIFACTS。');
  }
  const meta = JSON.parse(readFileSync(manifest,'utf8'));
  if (meta.target!==target || meta.profile!==profile || meta.sha256!==sha256(binary) ||
      meta.openapiSha256!==sha256(schema)) throw new Error('服务端平台、构建模式或文件校验失败 ' + dir);
  const contract = JSON.parse(readFileSync(schema,'utf8'));
  if (meta.version!==contract.info.version || meta.apiVersion!==contract['x-codial-api-version'] ||
      (expected && (meta.apiVersion!==expected.apiVersion || meta.openapiSha256!==expected.openapiSha256))) {
    throw new Error('服务端与客户端 API 不匹配。请核对版本或重新生成 SDK。');
  }
  return {meta,binary,manifest,schema,contract};
}
