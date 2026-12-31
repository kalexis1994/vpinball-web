import { closeSync, openSync, readSync, statSync } from 'node:fs';
import { basename, resolve } from 'node:path';

export function trustedBundles(paths) {
  const bundles = new Map();
  for (const path of paths) {
    const file = resolve(path);
    const size = statSync(file).size;
    if (!/\.vpb$/i.test(file) || size < 40 || size > 512 * 1024 ** 2) throw new Error('Invalid ranked bundle');
    const fd = openSync(file, 'r');
    const digest = Buffer.alloc(32);
    try {
      if (readSync(fd, digest, 0, 32, size - 32) !== 32) throw new Error('Missing bundle identity');
    } finally {
      closeSync(fd);
    }
    const table = digest.toString('hex');
    if (bundles.has(table)) throw new Error('Duplicate ranked edition');
    bundles.set(table, { table, title: basename(file).slice(0, -4), file, size });
  }
  if (!bundles.size) throw new Error('Pass trusted VPB paths to the verifier');
  return bundles;
}
