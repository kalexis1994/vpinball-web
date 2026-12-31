import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { Readable } from 'node:stream';
import { catalogHandler, verificationHandler } from '../verifier/functions.mjs';
import { downloadBundle } from '../verifier/storage.mjs';

const token = 'test'.repeat(12);
const env = { R2_ACCOUNT_ID: 'a'.repeat(32), R2_BUCKET: 'test-bundles',
  R2_ACCESS_KEY_ID: 'test', R2_SECRET_ACCESS_KEY: 'example' };
const table = 'b'.repeat(64);
const bytes = Buffer.from('fixture');
const entry = { table, title: 'Example', size: bytes.length,
  sha256: createHash('sha256').update(bytes).digest('hex') };
const manifest = { rules: 'active', tables: [entry] };
const job = { table, version: 'active', seed: 42, replay: { ticks: 12, events: [[5, 'Digit1', true]] } };
const headers = { 'x-replay-protocol': '1', authorization: 'Bearer ' + token };

async function invoke(handler, method, body = '', overrides = {}) {
  const request = Readable.from([Buffer.from(body)]);
  request.method = method;
  request.headers = { ...headers, ...overrides };
  const response = {
    writeHead(status, fields) { this.status = status; this.fields = fields; },
    end(value) { this.body = JSON.parse(value); },
  };
  await handler(request, response);
  assert.match(response.fields['cache-control'], /no-store/);
  return response;
}

test('both functions fail closed without a secret and reject browser or stale protocol requests', async t => {
  const original = process.env;
  process.env = { ...env };
  t.after(() => { process.env = original; });
  const catalog = catalogHandler(manifest);
  const verify = verificationHandler(manifest, manifest);
  for (const [handler, method] of [[catalog, 'GET'], [verify, 'POST']]) {
    delete process.env.REPLAY_TOKEN;
    assert.equal((await invoke(handler, method)).status, 403);
    process.env.REPLAY_TOKEN = token;
    for (const extra of [{ authorization: '' }, { origin: 'https://example.org' }, { 'x-replay-protocol': '0' }]) {
      assert.equal((await invoke(handler, method, '', extra)).status, 403);
    }
  }
  assert.deepEqual((await invoke(catalog, 'GET')).body, { rules: 'active', tables: [{ table, title: 'Example' }] });
  assert.equal((await invoke(catalog, 'POST')).status, 405);
  assert.equal((await invoke(verify, 'GET')).status, 405);
});

test('bad inputs never fetch R2, overlapping machines retry, and failed downloads release the slot', async t => {
  const original = process.env;
  process.env = { ...env, REPLAY_TOKEN: token };
  t.after(() => { process.env = original; });
  const started = Promise.withResolvers();
  const download = Promise.withResolvers();
  const storage = t.mock.method(globalThis, 'fetch', async () => {
    started.resolve();
    return download.promise;
  });
  const handler = verificationHandler(manifest, manifest);
  const post = body => invoke(handler, 'POST', JSON.stringify(body));
  for (const change of [{ seed: 0 }, { table: 'unknown' }, { version: 'other' },
    { replay: { ticks: 900001, events: job.replay.events } }, { replay: { ticks: 12, events: [] } }]) {
    assert.equal((await post({ ...job, ...change })).status, 400);
  }
  assert.equal((await invoke(handler, 'POST', '{')).status, 400);
  assert.equal((await invoke(handler, 'POST', 'x'.repeat(270001))).status, 413);
  assert.equal(storage.mock.callCount(), 0);
  const first = post(job);
  await started.promise;
  assert.equal((await post(job)).status, 503);
  assert.equal(storage.mock.callCount(), 1);
  download.resolve(new Response(null, { status: 404 }));
  assert.equal((await first).status, 503);
  assert.equal((await post(job)).status, 503);
  assert.equal(storage.mock.callCount(), 2);
});

test('private bundle downloads reject corrupt, truncated and oversized objects before WASM', async t => {
  let body;
  t.mock.method(globalThis, 'fetch', async req => {
    assert.equal(req.url, `https://${env.R2_ACCOUNT_ID}.r2.cloudflarestorage.com/test-bundles/${table}.vpb`);
    assert.equal(req.redirect, 'error');
    assert.match(req.headers.get('authorization'), /^AWS4-HMAC-SHA256 /);
    return new Response(body, { headers: { 'content-length': String(entry.size) } });
  });
  for (body of ['changed', 'short', 'too long']) await assert.rejects(downloadBundle(entry, env));
  body = bytes;
  assert.deepEqual(await downloadBundle(entry, env), bytes);
});
