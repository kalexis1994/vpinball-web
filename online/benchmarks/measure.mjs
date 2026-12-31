// This process measures one cold invocation. Never send private files off host.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { createReadStream, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { Readable } from 'node:stream';

const [, , functions, file, recording] = process.argv;
const { table, seed, game } = JSON.parse(readFileSync(recording, 'utf8'));
const token = randomBytes(32).toString('hex');
Object.assign(process.env, {
  REPLAY_TOKEN: token, R2_ACCOUNT_ID: '0'.repeat(32), R2_BUCKET: 'local-benchmark',
  R2_ACCESS_KEY_ID: 'example', R2_SECRET_ACCESS_KEY: 'unused',
});
const request = globalThis.fetch;
let downloads = 0;
// Replace only the storage transport. Exercise signing, response streaming,
// digest validation and transfer to the actual worker inside the artifact.
globalThis.fetch = async input => {
  assert.equal(input.url, `https://${process.env.R2_ACCOUNT_ID}.r2.cloudflarestorage.com/local-benchmark/${table}.vpb`);
  assert.equal(input.redirect, 'error');
  assert.match(input.headers.get('authorization'), /^AWS4-HMAC-SHA256 /);
  downloads++;
  const stream = createReadStream(file, { highWaterMark: 256 * 1024 });
  return new Response(Readable.toWeb(stream, { strategy: { highWaterMark: 1 } }),
    { headers: { 'content-length': String(statSync(file).size) } });
};
async function handler(name) {
  const folder = join(functions, name + '.func');
  const config = JSON.parse(readFileSync(join(folder, '.vc-config.json'), 'utf8'));
  return (await import(pathToFileURL(join(folder, config.handler)))).default;
}
const catalog = await handler('tables');
let verify;
const server = createServer((req, res) => req.url === '/tables' ? catalog(req, res) : verify(req, res));
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const origin = 'http://127.0.0.1:' + server.address().port;
const headers = { authorization: 'Bearer ' + token, 'x-replay-protocol': '1', 'content-type': 'application/json' };
try {
  const { rules, tables } = await (await request(origin + '/tables', { headers })).json();
  assert.ok(tables.some(row => row.table === table));
  const body = JSON.stringify({ table, version: rules, replay: game.replay, seed });
  const start = performance.now();
  const cpu = process.cpuUsage();
  verify = await handler('verify');
  const response = await request(origin + '/verify', { method: 'POST', headers, body });
  const actual = await response.json();
  const usage = process.cpuUsage(cpu);
  const wallMs = Math.round(performance.now() - start);
  const cpuMs = Math.round((usage.user + usage.system) / 1000);
  assert.equal(response.status, 200);
  assert.equal(downloads, 1);
  const { durationMs, outcome, score } = game;
  assert.deepEqual(actual.game, { durationMs, outcome, score });
  assert.equal(outcome, 'finished');
  assert.ok(score > 0);
  console.log(JSON.stringify({ score, durationMs, ticks: game.replay.ticks, cpuMs, wallMs,
    peakMiB: Math.ceil(process.resourceUsage().maxRSS / 1024) }));
} finally {
  server.close();
}
