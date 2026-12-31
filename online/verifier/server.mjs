// Local development only. The Worker owns authentication, tickets and all writes.
import { createServer } from 'node:http';
import { trustedBundles } from './catalog.mjs';
import { loadEngine, runReplay } from './engine.mjs';
import { authorized, readJob, reply } from './protocol.mjs';

const token = process.env.REPLAY_TOKEN;
if (token !== undefined && token.length < 32) throw new Error('Invalid verifier token');
const engine = loadEngine();
await engine.compile();
const bundles = trustedBundles(process.argv.slice(2));
const tables = Array.from(bundles.values(), ({ table, title }) => ({ table, title }));

// Keep at most one ROM and WASM machine resident. A short queue absorbs
// simultaneous submissions without retaining unbounded replay payloads.
let pending = 0;
let tail = Promise.resolve();
function enqueue(data, response) {
  const deadline = Date.now() + 60_000;
  const job = tail.then(() => {
    if (response.destroyed || Date.now() > deadline) throw new Error('Replay expired in queue');
    return runReplay(engine, { ...data, file: bundles.get(data.table).file });
  });
  tail = job.catch(() => {});
  return job;
}

createServer(async (req, res) => {
  if (req.headers.host !== '127.0.0.1:8790' || req.headers.origin ||
      req.headers['x-replay-protocol'] !== '1' || (token && !authorized(req.headers, token))) {
    return reply(res, 403);
  }
  if (req.method === 'GET' && req.url === '/tables') return reply(res, 200, { rules: engine.rules, tables });
  if (req.method !== 'POST' || req.url !== '/verify') return reply(res, 404);
  if (pending >= 3) return reply(res, 503);
  pending++;
  try {
    const { job, status } = await readJob(req, engine.rules, bundles);
    if (!job) return reply(res, status);
    const game = await enqueue(job, res);
    reply(res, 200, { game });
  } catch {
    reply(res, 503);
  } finally {
    pending--;
  }
}).listen(8790, '127.0.0.1', () => console.log('Local verifier ready for %d tables', tables.length));
