import {execFileSync} from 'node:child_process';
import {installBinary} from './install.mjs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {artifactRoot, binaryName, host, inspectLocal, writeArtifact} from '../client-kit/artifacts.mjs';

const profile = process.argv[2];
if (!['debug','release'].includes(profile)) throw new Error('Use debug or release');
const cwd = fileURLToPath(new URL('../../server/',import.meta.url));
const target = join(cwd,'target');
execFileSync('cargo', ['build','--locked','--target-dir',target,'-p','codial-server',
  ...(profile==='release'?['--release']:[])],{cwd,stdio:'inherit'});
const exe = join(target, profile, binaryName(host));
const dir = join(artifactRoot,profile,host);
writeArtifact(dir,inspectLocal(profile,exe),installBinary);
console.log('[codial] 服务端独立产物',dir);
