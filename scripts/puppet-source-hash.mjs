// puppet/ 的原始碼雜湊（build-puppet 與測試共用）：Cargo.toml 與 src/ 底下的 .rs，換行一律當 \n。
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';

export function puppetSourceHash(root) {
  const crate = path.join(root, 'puppet');
  const walk = (dir) => readdirSync(dir).sort().flatMap((name) => {
    const file = path.join(dir, name);
    return statSync(file).isDirectory() ? walk(file) : [file];
  });
  const files = [path.join(crate, 'Cargo.toml'), ...walk(path.join(crate, 'src')).filter((file) => file.endsWith('.rs'))];
  const hash = createHash('sha256');
  for (const file of files) {
    hash.update(path.relative(crate, file).split(path.sep).join('/'));
    hash.update('\0');
    hash.update(readFileSync(file, 'utf8').replace(/\r\n/g, '\n'));
    hash.update('\0');
  }
  return hash.digest('hex');
}
