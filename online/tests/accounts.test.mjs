import test from 'node:test';
import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';

const origin = 'http://127.0.0.1:8091';
const send = 'auth/email-otp/send-verification-otp';
const verify = 'auth/sign-in/email-otp';

// The full ROM and profile suite can exceed the local Worker's 90 requests
// per minute. Pace the client before sending, preserving every status assertion.
const sentAt = [];
async function request(path, data, cookie = '', from = origin) {
  while (sentAt.length >= 85) {
    const remaining = sentAt[0] + 61_000 - Date.now();
    if (remaining > 0) await delay(remaining);
    else sentAt.shift();
  }
  sentAt.push(Date.now());
  const port = process.env.VPW_WORKER_PORT === '8788' ? 8788 : 8787;
  return fetch('http://127.0.0.1:' + port + '/api/' + path, {
    method: data ? 'POST' : 'GET',
    headers: { origin: from, cookie, 'content-type': 'application/json' },
    body: data ? JSON.stringify(data) : undefined,
    redirect: 'manual',
  });
}

async function issueCode(email) {
  const messages = () => globSync('.wrangler/tmp/email/*/email-text/*.txt');
  const existing = new Set(messages());
  const response = await request(send, { email });
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { ok: true });
  // The local email service can finish writing after the HTTP response.
  for (let attempt = 0; attempt < 80; attempt++) {
    const file = messages().find(path => !existing.has(path));
    const code = file && readFileSync(file, 'utf8').match(/\b\d{8}\b/)?.[0];
    if (code) return code;
    await delay(50);
  }
  assert.fail('Expected a simulated local email');
}

test('no public auth passthrough, cross-site writes or anonymous profile claims', async () => {
  assert.equal((await request('rankings')).status, 401);
  assert.equal((await request('rankings?view=player&nickname=ArcadeAce')).status, 401);
  assert.equal((await request('rankings', { action: 'start' })).status, 401);
  assert.equal((await request('rankings', { action: 'submit' }, '', 'https://other.example')).status, 403);
  assert.equal((await request('player')).status, 401);
  assert.equal((await request('player', { nickname: 'Player' })).status, 401);
  assert.equal((await request('player/badge', { badge: 'heart' })).status, 401);
  assert.equal((await request('auth/sign-up/email', {})).status, 404);
  assert.equal((await request('auth/get-session')).status, 404);
  assert.equal((await request(send, {}, '', 'https://other.example')).status, 403);
  assert.equal((await request(send, { email: 'bad' })).status, 400);
});

test('independently verified accelerated games are held and forged scores rejected', {
  skip: !process.env.VPW_RANKED_TABLE,
}, async () => {
  const { playRanked } = await import('./play-ranked.mjs');
  const email = randomUUID() + '@example.com';
  const nickname = 'Replay_' + randomUUID().slice(0, 7);
  const login = await request(verify, { email, otp: await issueCode(email) });
  const cookie = login.headers.getSetCookie().find(value => value.includes('session_token=')).split(';')[0];
  assert.equal((await request('player', { nickname }, cookie)).status, 200);
  const file = process.env.VPW_RANKED_TABLE;
  const bytes = readFileSync(file);
  const table = bytes.subarray(-32).toString('hex');
  const post = body => request('rankings', body, cookie);
  const board = async key => (await request('rankings?table=' + key, undefined, cookie)).json();
  const catalog = await request('rankings', undefined, cookie);
  assert.equal(catalog.status, 200);
  const { tables } = await catalog.json();
  assert.ok(tables.some(entry => entry.table === table));
  assert.equal((await post({ action: 'start', table: 'unknown' })).status, 400);
  for (const tamper of [false, true]) {
    const start = await post({ action: 'start', table });
    assert.equal(start.status, 200);
    const { ticket, seed } = await start.json();
    const result = playRanked(bytes, seed, /F-14/i.test(file));
    assert.ok(result?.score > 0, 'Expected a completed single-player game');
    const { score, durationMs, replay } = result;
    const submission = { action: 'submit', ticket, score: score + Number(tamper), durationMs, replay };
    const malformed = { ticks: 300, events: [[100, 'Digit1', true], [0, 'Space', false]] };
    assert.equal((await post({ ...submission, replay: malformed })).status, 400);
    assert.equal((await post({ ...submission, replay: { ...replay, ticks: 900001 } })).status, 400);
    assert.equal((await post({ ...submission, ticket: randomUUID() })).status, 409);
    const responses = await Promise.all([post(submission), post(submission)]);
    assert.deepEqual(responses.map(r => r.status).sort(), [202, 409]);
    let resultBoard = await board(table);
    for (let attempt = 0; resultBoard.latest === 'verifying' && attempt < 45; attempt++) {
      assert.ok(!resultBoard.rows.some(row => row.mine));
      await delay(2000);
      resultBoard = await board(table);
    }
    const { rows, latest } = resultBoard;
    assert.equal(latest, tamper ? 'rejected' : 'review');
    assert.ok(!rows.some(row => row.mine || row.nickname === nickname));
    const other = tables.find(entry => entry.table !== table);
    if (other) assert.ok(!(await board(other.table)).rows.some(row => row.mine));
    console.log({ score, durationMs, ticks: replay.ticks, latest });
  }
});

test('local email, one-time use, signed session, nickname uniqueness and logout', async () => {
  const nickname = 'Ace_' + randomUUID().slice(0, 8);
  for (const first of [true, false]) {
    const email = randomUUID() + '@example.com';
    const otp = await issueCode(email);
    if (first) assert.equal((await request(send, { email: email.toUpperCase() })).status, 429);
    const login = await request(verify, { email, otp });
    assert.equal(login.status, 200);
    assert.deepEqual(await login.json(), { ok: true });
    assert.match(login.headers.get('cache-control'), /no-store/);
    const session = login.headers.getSetCookie().find(value => value.includes('session_token='));
    assert.match(session, /HttpOnly/i);
    assert.match(session, /SameSite=Lax/i);
    const cookie = session.split(';')[0];
    assert.equal((await request(verify, { email, otp })).status, 400);
    assert.equal((await request('player', undefined, cookie + 'x')).status, 401);
    const profile = await request('player', undefined, cookie);
    assert.deepEqual(await profile.json(), { signedIn: true, nickname: null });
    assert.equal((await request('player/badge', { badge: 'robot' }, cookie)).status, 409);
    assert.equal((await request('player', { nickname: 'Admin' }, cookie)).status, 400);
    const claim = await request('player', { nickname: first ? nickname : nickname.toLowerCase() }, cookie);
    assert.equal(claim.status, first ? 200 : 409);
    if (first) {
      const card = await claim.json();
      assert.match(card.joined, /^\d{4}-\d{2}-\d{2}$/);
      assert.deepEqual(card, { signedIn: true, nickname, badge: 'bolt', joined: card.joined });
      assert.equal((await request('player/badge', { badge: 'unknown' }, cookie)).status, 400);
      assert.equal((await request('player/badge', { badge: 'heart' }, cookie, 'https://other.example')).status, 403);
      const update = await request('player/badge', { badge: 'robot', nickname: 'Other' }, cookie);
      assert.deepEqual(await update.json(), { ...card, badge: 'robot' });
      assert.deepEqual(await (await request('player', undefined, cookie)).json(), { ...card, badge: 'robot' });
      assert.equal((await request('player', { nickname: 'Elsewhere' }, cookie)).status, 409);
    }
    assert.equal((await request('auth/sign-out', {}, cookie)).status, 200);
    assert.equal((await request('player', undefined, cookie)).status, 401);
  }
});

test('the correct code stops working after three incorrect attempts', async () => {
  const email = randomUUID() + '@example.com';
  const otp = await issueCode(email);
  const wrong = otp === '00000000' ? '00000001' : '00000000';
  for (const code of [wrong, wrong, wrong, otp]) {
    const result = await request(verify, { email, otp: code });
    assert.equal(result.status, 400);
    assert.equal(result.headers.has('set-cookie'), false);
  }
});

test('Google redirects are fixed by the server and protected by PKCE', async t => {
  const profile = await (await request('player')).json();
  if (!profile.google) {
    assert.equal((await request('auth/sign-in/social', {})).status, 404);
    t.diagnostic('Google disabled. Configure local test credentials to check the consent URL.');
    return;
  }
  const start = await request('auth/sign-in/social', {
    callbackURL: 'https://other.example/', scopes: ['profile'], accessType: 'offline',
  });
  const redirect = new URL((await start.json()).url);
  assert.equal(redirect.origin, 'https://accounts.google.com');
  assert.equal(redirect.searchParams.get('redirect_uri'), origin + '/api/auth/callback/google');
  assert.deepEqual(redirect.searchParams.get('scope').split(' ').sort(), ['email', 'openid']);
  assert.equal(redirect.searchParams.get('access_type'), 'online');
  assert.notEqual(redirect.searchParams.get('include_granted_scopes'), 'true');
  assert.equal(redirect.searchParams.get('code_challenge_method'), 'S256');
  assert.ok(redirect.searchParams.has('state') && redirect.searchParams.has('code_challenge'));
  const cancel = await request('auth/callback/google?error=access_denied');
  assert.equal(cancel.headers.get('location'), origin + '/?online=error');
});

test('private game history deduplicates submissions and ranks only completed scores by table', async () => {
  const games = 'player/games';
  assert.equal((await request(games)).status, 401);
  const email = randomUUID() + '@example.com';
  const login = await request(verify, { email, otp: await issueCode(email) });
  const cookie = login.headers.getSetCookie().find(value => value.includes('session_token=')).split(';')[0];
  const { owner } = await (await request(games + '?view=owner', undefined, cookie)).json();
  const game = {
    id: randomUUID(), owner, table: 'a'.repeat(64), title: 'Test table',
    outcome: 'finished', durationMs: 12345, score: 9876543210,
  };
  const save = async values => (await request(games, { ...game, ...values }, cookie)).status;
  assert.equal(await save({ owner: 'another account' }), 403);
  assert.equal(await save({ score: -1 }), 400);
  assert.equal(await save({ outcome: 'quit' }), 400);
  assert.equal(await save({}), 200);
  assert.equal(await save({}), 200);
  assert.equal(await save({ id: randomUUID(), score: 4 }), 200);
  assert.equal(await save({ id: randomUUID(), table: 'b'.repeat(64), score: 55 }), 200);
  for (const outcome of ['session', 'finished', 'quit']) {
    assert.equal(await save({ id: randomUUID(), outcome, score: null }), 200);
  }
  const read = async query => (await request(games + query, undefined, cookie)).json();
  const history = await read('');
  assert.equal(history.durationMs, 6 * game.durationMs);
  assert.equal(history.entries, 6);
  assert.equal(history.rows[0].outcome, 'quit');
  assert.equal(history.rows.length, 5);
  assert.equal((await read('?page=1')).rows.length, 1);
  const records = await read('?view=records');
  assert.equal(records.records, 2);
  assert.deepEqual(records.rows.map(row => row.score), [game.score, 55]);
  const profile = '?view=competition';
  const visitor = 'rankings?view=player&nickname=';
  for (const query of ['', 'ab', 'unknown%20name', 'ArcadeAce&page=-1', 'ArcadeAce&page=0.5']) {
    assert.equal((await request(visitor + query, undefined, cookie)).status, 400);
  }
  const missing = await request(visitor + randomUUID().slice(0, 8), undefined, cookie);
  assert.equal(missing.status, 404);
  assert.match(missing.headers.get('cache-control'), /private, no-store/);
  assert.equal((await request(games + profile)).status, 401);
  assert.equal((await read(profile)).total, 2);
  const progress = await read(profile + '&identity=' + game.table);
  assert.deepEqual(progress.scores.map(row => row.score), [4, game.score]);
  assert.equal(progress.scores[0].previous, game.score);
  for (const query of ['&mode=all', '&identity=wrong', '&page=-1']) {
    assert.equal((await request(games + profile + query, undefined, cookie)).status, 400);
  }
  assert.equal((await request(games + profile + '&identity=' + 'c'.repeat(64), undefined, cookie)).status, 404);
  assert.equal((await request(games + '?page=-1', undefined, cookie)).status, 400);
  await request('auth/sign-out', {}, cookie);
  assert.equal(await save({}), 401);
});
