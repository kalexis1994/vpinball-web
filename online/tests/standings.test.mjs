import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { cardStandings, leaderboard, periodStart } from '../src/standings.ts';

function fixture(t) {
  const db = new DatabaseSync(':memory:');
  t.after(() => db.close());
  db.exec(`CREATE TABLE user(id TEXT PRIMARY KEY);
    CREATE TABLE player_profile(user_id TEXT PRIMARY KEY REFERENCES user(id), nickname TEXT UNIQUE);`);
  for (const file of ['0004_player_games', '0005_ranked_games', '0006_replay_jobs', '0007_eligible_standings']) {
    db.exec(readFileSync(new URL('../migrations/' + file + '.sql', import.meta.url), 'utf8'));
  }
  const adapter = {
    prepare: sql => ({ bind: (...args) => () => db.prepare(sql).all(...args) }),
    batch: async queries => queries.map(query => ({ results: query() })),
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
    play, db,
    board: (user, edition = 'one', period) => leaderboard(adapter, user, edition, 'current', period),
    cards: user => cardStandings(adapter, user, 'current', ['one', 'two']),
  };
}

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
