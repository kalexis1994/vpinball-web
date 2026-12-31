import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { cardStandings, leaderboard, periodStart } from '../src/standings.ts';
import { competition } from '../src/competition.ts';
import { createHash } from 'node:crypto';

function fixture(t) {
  const db = new DatabaseSync(':memory:');
  t.after(() => db.close());
  db.exec(`CREATE TABLE user(id TEXT PRIMARY KEY);
    CREATE TABLE player_profile(user_id TEXT PRIMARY KEY REFERENCES user(id), nickname TEXT UNIQUE);`);
  for (const file of ['0004_player_games', '0005_ranked_games', '0006_replay_jobs', '0007_eligible_standings']) {
    db.exec(readFileSync(new URL('../migrations/' + file + '.sql', import.meta.url), 'utf8'));
  }
  const adapter = {
    prepare: sql => ({ bind: (...args) => ({
      all: () => ({ results: db.prepare(sql).all(...args) }),
    }) }),
    batch: async queries => queries.map(query => query.all()),
  };
  function play(user, score, options = {}) {
    const { edition = 'one', rules = 'current', status = 'verified', reason = null, released = null } = options;
    db.prepare('INSERT OR IGNORE INTO user VALUES (?)').run(user);
    db.prepare('INSERT OR IGNORE INTO player_profile VALUES (?,?)').run(user, user);
    db.prepare(`INSERT INTO ranked_game(ticket,user_id,table_key,rules,seed,status,score,duration_ms,review_reason,released_at)
      VALUES (?,?,?,?,1,?,?,30000,?,?)`)
      .run(crypto.randomUUID(), user, edition, rules, status, score, reason, released);
  }
  return {
    play, db, adapter,
    board: (user, edition = 'one', period) => leaderboard(adapter, user, edition, 'current', period),
    cards: user => cardStandings(adapter, user, 'current', ['one', 'two']),
  };
}

test('competition combines editions by identity, isolates accounts and separates held and private scores', async t => {
  const { play, db, adapter } = fixture(t);
  const identity = createHash('sha256').update('one').digest('hex');
  const catalog = { rules: 'current', tables: [{ table: 'one', title: 'Edition A' }, { table: 'two', title: 'Edition B' }] };
  const profile = (key = null, mode = 'personal', active = catalog) => competition(adapter, 'Ace', active, 0, key, mode);
  play('Ace', 450);
  play('Ace', 900);
  play('Ace', 1200, { reason: 'review' });
  play('Ace', 2500, { rules: 'old' });
  play('Ace', 3000, { edition: 'absent' });
  play('Ace', 200, { edition: 'two' });
  play('Other', 900);
  play('Leader', 1000);
  for (const [name, score] of [['Ace', 1500], ['Other', 1900]]) {
    db.prepare("INSERT INTO player_game VALUES (?, ?, ?, 'Local', 30000, 'finished', ?, 456)")
      .run(name, crypto.randomUUID(), identity, score);
  }
  const summary = await profile();
  assert.equal(summary.ranked, 2);
  assert.equal(summary.total, 2);
  assert.deepEqual(summary.tables.map(t => [t.title, t.place, t.best, t.score]), [
    ['Edition B', 1, 200, 200], ['Edition A', 2, 1500, 900],
  ]);
  assert.deepEqual((await profile(identity)).scores.map(row => row.score), [1500]);
  assert.deepEqual((await profile(identity, 'ranked')).scores.map(row => row.score), [900, 450]);
  assert.equal((await profile(summary.tables[0].identity)).mode, 'ranked');
  assert.equal(await competition(adapter, 'Nobody', catalog, 0, identity, 'ranked'), null);
  const fallback = await profile(null, 'personal', null);
  assert.equal(fallback.available, false);
  assert.equal(fallback.ranked, 0);
  assert.equal(fallback.tables[0].best, 1500);
});

test('score progression carries previous score and prior record across pages and same-second ties', async t => {
  const { db, adapter } = fixture(t);
  const identity = 'a'.repeat(64);
  db.exec("INSERT INTO user VALUES ('Ace')");
  const add = db.prepare("INSERT INTO player_game VALUES ('Ace', ?, ?, 'Local', 30000, 'finished', ?, 456)");
  for (const score of [1500, 100, 200, 200, 500, 900, null, 1700]) add.run(crypto.randomUUID(), identity, score);
  for (const key of ['b', 'c', 'd', 'e']) add.run(crypto.randomUUID(), key.repeat(64), 10);
  const read = (page, key = identity) => competition(adapter, 'Ace', null, page, key, 'personal');
  assert.equal((await read(0, null)).tables.length, 4);
  assert.equal((await read(1, null)).tables[0].identity, 'e'.repeat(64));
  const latest = await read(0);
  assert.equal(latest.pages, 2);
  assert.deepEqual(latest.scores.map(row => row.score), [1700, 900, 500, 200, 200]);
  assert.equal(latest.scores[4].previous, 100);
  assert.equal(latest.scores[4].priorBest, 1500);
  assert.equal(latest.scores[3].previous, 200);
  assert.equal((await read(1)).scores[1].priorBest, null);
  assert.equal(await read(2), null);
});

test('week and month use UTC boundaries and the receipt time, not the verification date', async t => {
  const sunday = new Date('2027-01-03T23:59:59Z');
  assert.equal(periodStart('week', sunday), Date.parse('2026-12-28') / 1000);
  assert.equal(periodStart('month', sunday), Date.parse('2027-01-01') / 1000);
  assert.equal(periodStart('week', new Date('2027-01-04')), Date.parse('2027-01-04') / 1000);
  const { play, board, db } = fixture(t);
  play('Test', 450);
  play('Test', 1800);
  play('Other', 800);
  db.exec('UPDATE ranked_game SET submitted = unixepoch() - 40*86400 WHERE score = 1800');
  for (const period of ['month', 'week']) {
    assert.deepEqual((await board('Test', 'one', period)).personal, { place: 2, score: 450, gap: 350 });
  }
  assert.equal((await board('Test')).personal.place, 1);
});

test('the world rank counts distinct players above the best and includes places outside the top ten', async t => {
  const { play, board, cards } = fixture(t);
  for (let i = 1; i <= 14; i++) {
    play('Player' + i, 10000 - i * 100);
    play('Player' + i, 8900 - i * 100);
  }
  play('Ace', 8700);
  play('Ace', 8500);
  const result = await board('Ace');
  assert.equal(result.rows.length, 10);
  assert.ok(result.rows.every(row => !row.mine));
  assert.deepEqual(result.personal, { place: 13, score: 8700, gap: 100 });
  const [card] = (await cards('Ace')).scores;
  assert.equal(card.place, 13);
  assert.equal(card.score, 8700);
  assert.equal((await board('Player14')).personal.place, 15);
  assert.equal((await board('Player1')).personal.gap, null);
});

test('private bests, held scores, other editions and other rules cannot inflate a world rank', async t => {
  const { play, board, cards, db } = fixture(t);
  play('Ace', 900);
  play('Rival', 920);
  play('Rival', 8000, { reason: 'review', released: 1 });
  play('Ace', 8001, { reason: 'review' });
  play('Ace', 10000, { rules: 'past' });
  play('Ace', 9800, { edition: 'two' });
  play('Ace', null, { status: 'verifying' });
  play('Rival', null, { status: 'rejected' });
  for (const [name, score] of [['Ace', 9500], ['Ace', 9400], ['Rival', 12345]]) {
    db.prepare(`INSERT INTO player_game VALUES (?, ?, 'key', 'Test', 30000, 'finished', ?, 123)`)
      .run(name, crypto.randomUUID(), score);
  }
  const result = await board('Ace');
  assert.deepEqual(result.personal, { place: 2, score: 900, gap: 7100 });
  assert.equal(result.latest, 'verifying');
  const summary = await cards('Ace');
  assert.deepEqual(summary.records.map(row => row.best), [9500]);
  const first = summary.scores.find(row => row.edition === 'one');
  assert.deepEqual([first.place, first.score, first.pending], [2, 900, 1]);
  assert.equal(summary.scores.find(row => row.edition === 'two').place, 1);
  assert.equal((await board('Visitor')).personal, null);
});
