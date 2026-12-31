// Create a standalone Vercel Build Output v3 directory. Never copy the workspace,
// the original VPBs, the benchmark inputs or a development environment file.
import { createReadStream } from 'node:fs';
import { copyFile, mkdir, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { trustedBundles } from './catalog.mjs';
import { loadEngine } from './engine.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const [, , destination, ...files] = process.argv;
if (!destination) throw new Error('Usage: node build.mjs <new directory> <trusted VPBs...>');
const bundles = trustedBundles(files);
const engine = loadEngine();
await engine.compile();
const output = resolve(destination, '.vercel/output');
await mkdir(dirname(output), { recursive: true });
await mkdir(output); // Refuse to mix this build with any existing deployment.
const tables = [];
for (const { file, table, title, size } of bundles.values()) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  tables.push({ table, title, size, sha256: hash.digest('hex') });
}
const dependency = resolve(dirname(fileURLToPath(import.meta.resolve('aws4fetch'))), '..');
for (const name of ['tables', 'verify']) {
  const dir = join(output, 'functions', name + '.func');
  const copy = async (relative, source = join(root, relative)) => {
    const target = join(dir, relative);
    await mkdir(dirname(target), { recursive: true });
    await copyFile(source, target);
  };
  for (const module of ['functions', 'engine', 'storage', 'protocol']) {
    await copy('online/verifier/' + module + '.mjs');
  }
  await copy('online/src/replays/inputs.ts');
  for (const file of ['package.json', 'LICENSE', 'dist/aws4fetch.esm.mjs']) {
    await copy('node_modules/aws4fetch/' + file, join(dependency, file));
  }
  if (name === 'verify') {
    await copy('online/verifier/runner.mjs');
    await copy('web/src/wasm/vpw_player_bg.wasm');
    await copy('web/src/wasm/vpw_player.js');
    for (const [script] of engine.scripts) await copy('web/src/scripts/' + script);
  }
  const config = {
    runtime: 'nodejs24.x', handler: 'index.mjs', launcherType: 'Nodejs',
    memory: name === 'verify' ? 4096 : 2048, regions: ['iad1'],
    maxDuration: name === 'verify' ? 360 : 10,
  };
  await writeFile(join(dir, '.vc-config.json'), JSON.stringify(config));
  await writeFile(join(dir, 'package.json'), JSON.stringify({ type: 'module' }));
  await writeFile(join(dir, 'manifest.json'), JSON.stringify({ rules: engine.rules, tables }));
  await copy('index.mjs', join(root, 'online/verifier/entries', name + '.mjs'));
}
await writeFile(join(output, 'config.json'), JSON.stringify({ version: 3 }));
console.log('Built private replay functions for', tables.length, 'editions in', output);
