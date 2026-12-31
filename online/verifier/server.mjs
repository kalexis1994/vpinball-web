// Local development only. The Worker owns authentication, tickets and all writes.
import { createServer } from 'node:http';
import { openSync, readSync, closeSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { basename, resolve } from 'node:path';
import { createHash, timingSafeEqual } from 'node:crypto';
import { Worker } from 'node:worker_threads';

// Only loopback clients are allowed by default. A private HTTPS reverse proxy
// must set the upstream Host to 127.0.0.1:8790 and preserve Authorization.
const token = process.env.REPLAY_TOKEN;
if (token !== undefined && token.length < 32) throw new Error('Invalid verifier token');
const expected = token && Buffer.from('Bearer ' + token);
const scriptsDir = new URL('../../web/src/scripts/', import.meta.url);
const scripts = readdirSync(scriptsDir).filter(name => name.endsWith('.vbs')).sort()
  .map(name => [name, readFileSync(new URL(name, scriptsDir), 'utf8')]);
const wasm = readFileSync(new URL('../../web/src/wasm/vpw_player_bg.wasm', import.meta.url));
const module = await WebAssembly.compile(wasm);
const rules = createHash('sha256').update(wasm).update(JSON.stringify(scripts)).digest('hex');
const bundles = new Map();
for (const path of process.argv.slice(2)) {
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
  bundles.set(digest.toString('hex'), file);
}
if (!bundles.size) throw new Error('Pass trusted VPB paths to the verifier');
const tables = Array.from(bundles, ([table, file]) => ({ table, title: basename(file).slice(0, -4) }));

function run(data) {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL('./runner.mjs', import.meta.url), {
      workerData: { ...data, module, scripts, file: bundles.get(data.table) },
      env: {},
      stdout: true, stderr: true,
    });
    worker.stdout.resume();
    worker.stderr.resume();
    const timeout = setTimeout(() => worker.terminate(), 300_000);
    worker.once('message', resolve);
    worker.once('error', reject);
    worker.once('exit', () => {
      clearTimeout(timeout);
      reject(new Error('Verifier stopped without a result'));
    });
  });
}

// Keep at most one ROM and WASM machine resident. A short queue absorbs
// simultaneous submissions without retaining unbounded replay payloads.
let pending = 0;
let tail = Promise.resolve();
function enqueue(data, response) {
  const deadline = Date.now() + 60_000;
  const job = tail.then(() => {
    if (response.destroyed || Date.now() > deadline) throw new Error('Replay expired in queue');
    return run(data);
  });
  tail = job.catch(() => {});
  return job;
}

createServer(async (req, res) => {
  const reply = (status, obj = {}) => {
    res.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' });
    res.end(JSON.stringify(obj));
  };
  if (req.headers.host !== '127.0.0.1:8790' || req.headers.origin ||
      req.headers['x-replay-protocol'] !== '1') return reply(403);
  if (expected) {
    const auth = Buffer.from(req.headers.authorization ?? '');
    if (auth.length !== expected.length || !timingSafeEqual(auth, expected)) return reply(403);
  }
  if (req.method === 'GET' && req.url === '/tables') return reply(200, { rules, tables });
  if (req.method !== 'POST' || req.url !== '/verify') return reply(404);
  if (pending >= 3) return reply(503);
  pending++;
  try {
    const chunks = [];
    let size = 0;
    for await (const chunk of req) {
      size += chunk.length;
      if (size > 270_000) return reply(413);
      chunks.push(chunk);
    }
    const { table, seed, replay, version } = JSON.parse(Buffer.concat(chunks));
    if (version !== rules || !bundles.has(table) || !Number.isInteger(seed) || seed < 1 ||
        seed > 0xffffffff || !Array.isArray(replay?.events)) return reply(400);
    const game = await enqueue({ table, seed, replay }, res);
    reply(200, { game });
  } catch {
    reply(503);
  } finally {
    pending--;
  }
}).listen(8790, '127.0.0.1', () => console.log('Local verifier ready for %d tables', tables.length));
