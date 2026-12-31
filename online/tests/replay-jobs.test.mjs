import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { processReplay, recoverReplays, submit } from '../src/replays/jobs.ts';

// Exercise the real migrations and conditional writes with controlled delivery
// failures. The integration suite uses the Wrangler queue and a real ROM.
function fixture(t) {
  const sql = new DatabaseSync(':memory:');
  t.after(() => sql.close());
  sql.exec("CREATE TABLE player_profile(user_id TEXT PRIMARY KEY); INSERT INTO player_profile VALUES('a');");
  for (const file of ['0005_ranked_games', '0006_replay_jobs']) {
    sql.exec(readFileSync(new URL('../migrations/' + file + '.sql', import.meta.url), 'utf8'));
  }
  const ticket = crypto.randomUUID();
  sql.prepare(`INSERT INTO ranked_game (ticket,user_id,table_key,rules,seed,issued)
    VALUES (?,'a','fixture','version',42,unixepoch()-100)`).run(ticket);
  const DB = {
    prepare(query) {
      const statement = sql.prepare(query);
      return {
        bind: (...values) => ({
          first: async () => statement.get(...values),
          run: async () => ({ meta: statement.run(...values) }),
        }),
        all: async () => ({ results: statement.all() }),
      };
    },
  };
  const jobs = [];
  const env = { DB, PLAYER_ORIGIN: 'http://127.0.0.1:8091', REPLAY_JOBS: {
    send: async id => jobs.push(id),
    sendBatch: async batch => jobs.push(...batch.map(m => m.body)),
  } };
  const submission = { ticket, score: 12345, durationMs: 41000,
    replay: { ticks: 46000, events: [[1234, 'Digit1', true]] } };
  const read = () => sql.prepare('SELECT * FROM ranked_game').get();
  return { env, jobs, submission, sql, read };
}

function verified() {
  return Response.json({ game: { score: 12345, durationMs: 41000, outcome: 'finished' } });
}

test('only the ticket owner can enqueue, and duplicates never run a second simulation', async t => {
  const { env, jobs, submission, read } = fixture(t);
  assert.equal((await submit(env, 'b', submission)).status, 409);
  assert.equal((await submit(env, 'a', submission)).status, 202);
  const request = t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url, 'http://127.0.0.1:8790/verify');
    assert.deepEqual(JSON.parse(options.body), {
      replay: submission.replay, table: 'fixture', seed: 42, version: 'version',
    });
    return verified();
  });
  assert.deepEqual(jobs, [read().job_id]);
  await Promise.all([processReplay(env, jobs[0]), processReplay(env, jobs[0])]);
  await processReplay(env, jobs[0]);
  assert.equal(request.mock.callCount(), 1);
  assert.equal(read().status, 'verified');
  assert.equal(read().review_reason, null);
  assert.equal(read().inputs, null);
  assert.equal(read().claimed_score, null);
});

test('lost delivery and interrupted work are recovered without reopening tickets', async t => {
  const { env, jobs, submission, sql, read } = fixture(t);
  env.REPLAY_JOBS.send = async () => { throw new Error('offline'); };
  assert.equal((await submit(env, 'a', submission)).status, 202);
  assert.equal((await submit(env, 'a', submission)).status, 409);
  sql.exec('UPDATE ranked_game SET submitted = unixepoch()-200, lease_until = unixepoch()+120');
  await recoverReplays(env);
  assert.equal(jobs.length, 0);
  sql.exec('UPDATE ranked_game SET lease_until = unixepoch()-1');
  await recoverReplays(env);
  assert.deepEqual(jobs, [read().job_id]);
  t.mock.method(globalThis, 'fetch', async () => verified());
  await processReplay(env, jobs[0]);
  assert.equal(read().status, 'verified');
});

test('outages are distinct from mismatches, retries are bounded and inputs expire', async t => {
  const { env, jobs, submission, read } = fixture(t);
  await submit(env, 'a', submission);
  const request = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 503 }));
  for (let retry = 0; retry < 2; retry++) {
    await assert.rejects(processReplay(env, jobs[0]));
    assert.equal(read().status, 'verifying');
    assert.ok(read().inputs);
  }
  await processReplay(env, jobs[0]);
  await processReplay(env, jobs[0]);
  assert.equal(request.mock.callCount(), 3);
  assert.equal(read().verification_failed, 1);
  assert.equal(read().inputs, null);
  assert.equal(read().score, null);
});

test('an expired lease cannot overwrite a newer decision', async t => {
  const { env, jobs, submission, sql, read } = fixture(t);
  await submit(env, 'a', submission);
  const late = Promise.withResolvers();
  const running = Promise.withResolvers();
  const request = t.mock.method(globalThis, 'fetch', async () => verified());
  request.mock.mockImplementationOnce(async () => {
    running.resolve();
    return late.promise;
  });
  const first = processReplay(env, jobs[0]);
  await running.promise;
  sql.exec('UPDATE ranked_game SET lease_until = unixepoch()-1');
  await processReplay(env, jobs[0]);
  late.resolve(Response.json({ game: null }));
  await first;
  assert.equal(read().attempts, 2);
  assert.equal(read().status, 'verified');
  assert.equal(read().score, submission.score);
});

test('remote verification requires configured HTTPS and a dedicated service secret', async t => {
  const { env, jobs, submission } = fixture(t);
  await submit(env, 'a', submission);
  env.PLAYER_ORIGIN = 'https://player.example';
  const request = t.mock.method(globalThis, 'fetch', async () => verified());
  await assert.rejects(processReplay(env, jobs[0]));
  env.REPLAY_TOKEN = crypto.randomUUID();
  env.REPLAY_ORIGIN = 'http://verifier.example';
  await assert.rejects(processReplay(env, jobs[0]));
  assert.equal(request.mock.callCount(), 0);
  env.REPLAY_ORIGIN = 'https://verifier.example';
  await processReplay(env, jobs[0]);
  const [url, options] = request.mock.calls[0].arguments;
  assert.equal(url, 'https://verifier.example/verify');
  assert.equal(options.redirect, 'manual');
  assert.equal(options.headers.get('Authorization'), 'Bearer ' + env.REPLAY_TOKEN);
});
