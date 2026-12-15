import {execFileSync} from 'node:child_process';
import {copyFileSync, mkdirSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {artifactRoot, binaryName, host, sha256} from '../client-kit/artifacts.mjs';

const profile = process.argv[2];
if (!['debug','release'].includes(profile)) throw new Error('Use debug or release');
const cwd = fileURLToPath(new URL('../../server/',import.meta.url));
const target = join(cwd,'target');
execFileSync('cargo', ['build','--locked','--target-dir',target,'-p','codial-server',
  ...(profile==='release'?['--release']:[])],{cwd,stdio:'inherit'});
const exe = join(target, profile, binaryName(host));
const schema = JSON.parse(execFileSync(exe,['openapi'],{encoding:'utf8',maxBuffer:16*1024*1024}));
const dir = join(artifactRoot,profile,host);
mkdirSync(dir,{recursive:true});
const binary = join(dir,binaryName(host));
const spec = join(dir,'openapi.json');
copyFileSync(exe,binary);
writeFileSync(spec, JSON.stringify(schema,null,2)+'\n');
const manifest = {target:host, profile, version:schema.info.version,
  apiVersion:schema['x-codial-api-version'], sha256:sha256(binary), openapiSha256:sha256(spec)};
writeFileSync(join(dir,'manifest.json'), JSON.stringify(manifest,null,2)+'\n');
console.log('[codial] 服务端独立产物',dir);
