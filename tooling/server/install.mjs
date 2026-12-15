import {copyFileSync, existsSync, renameSync, unlinkSync} from 'node:fs';
import {randomUUID} from 'node:crypto';
import {sha256} from '../client-kit/artifacts.mjs';

// Windows allows moving a running image but may deny replacing it in place.
export function installBinary(source, destination) {
  if (existsSync(destination) && sha256(source) === sha256(destination)) return;
  const stage = destination + '.' + randomUUID() + '.new';
  const previous = stage + '.running';
  copyFileSync(source, stage);
  try {
    try {
      renameSync(stage, destination);
    } catch (error) {
      if (process.platform !== 'win32' ||
          !['EBUSY', 'EPERM', 'EACCES'].includes(error.code) || !existsSync(destination)) throw error;
      renameSync(destination, previous);
      try {
        renameSync(stage, destination);
      } catch (installError) {
        renameSync(previous, destination);
        throw installError;
      }
      try {
        unlinkSync(previous);
      } catch {
        console.warn('[codial] 旧服务仍在运行，已保留旧文件', previous);
      }
    }
  } finally {
    if (existsSync(stage)) unlinkSync(stage);
  }
}
