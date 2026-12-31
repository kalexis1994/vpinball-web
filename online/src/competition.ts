import { eligible, playerStandings } from './standings.ts';
import type { Catalog } from './replays/verifier';

const tablesPerPage = 4;
const scoresPerPage = 5;
type Mode = 'personal' | 'ranked';
type Score = { day: string; score: number; previous: number | null; priorBest: number | null };

// Match gameHistory.tableKey even on devices without a local copy of the VPB.
async function historyKey(edition: string) {
  const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(edition));
  return Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, '0')).join('');
}

async function progression(db: D1Database, user: string, key: string, rules: string, mode: Mode, page: number) {
  // Keep the two observations of a ranked game in separate series. Compute
  // deltas before pagination so the oldest row still has its predecessor.
  const source = mode === 'ranked'
    ? `SELECT score, coalesce(submitted, issued) AS played, rowid AS seq FROM ranked_game
       WHERE user_id = ? AND table_key = ? AND rules = ? AND ${eligible}`
    : `SELECT score, ended_at AS played, rowid AS seq FROM player_game
       WHERE user_id = ? AND table_key = ? AND score IS NOT NULL`;
  const query = db.prepare(`WITH games AS (${source})
    SELECT score, date(played, 'unixepoch') AS day, count(*) OVER () AS total,
      lag(score) OVER (ORDER BY played, seq) AS previous,
      max(score) OVER (ORDER BY played, seq ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS priorBest
    FROM games ORDER BY played DESC, seq DESC LIMIT ? OFFSET ?`)
    .bind(user, key, ...(mode === 'ranked' ? [rules] : []), scoresPerPage, page * scoresPerPage);
  const { results } = await query.all<Score & { total: number }>();
  if (page > 0 && !results.length) return null;
  const pages = Math.ceil((results[0]?.total ?? 0) / scoresPerPage);
  const scores = results.map(({ day, score, previous, priorBest }) => ({ day, score, previous, priorBest }));
  return { mode, page, pages, scores };
}

export async function competition(db: D1Database, user: string, catalog: Catalog | null,
  page: number, identity: string | null, mode: Mode) {
  const rules = catalog?.rules ?? '';
  const editions = await Promise.all((catalog?.tables ?? []).map(async ({ table, title }) =>
    ({ edition: table, title, identity: await historyKey(table) })));
  const byIdentity = new Map(editions.map(item => [item.identity, item]));
  const filter = identity ? { identity, edition: byIdentity.get(identity)?.edition } : undefined;
  const { records, scores } = await playerStandings(db, user, rules, editions.map(t => t.edition), filter);
  const verified = new Map(scores.map(row => [row.edition, row]));
  const personal = new Map(records.map(row => [row.identity, row]));
  const keys = new Set(personal.keys());
  for (const item of editions) {
    if (verified.get(item.edition)?.score) keys.add(item.identity);
  }
  const tables = Array.from(keys, key => {
    const record = personal.get(key);
    const item = byIdentity.get(key);
    const rank = item && verified.get(item.edition);
    return {
      identity: key, title: item?.title ?? record!.title, edition: item?.edition,
      best: Math.max(record?.best ?? 0, rank?.score ?? 0), personal: record?.best,
      score: rank?.score, place: rank?.place, pending: !!rank?.pending,
    };
  });
  if (identity) {
    const table = tables.find(row => row.identity === identity);
    if (!table) return null;
    const series = table.edition && (mode === 'ranked' || !table.personal) ? 'ranked' : 'personal';
    const key = series === 'ranked' ? table.edition! : identity;
    const history = await progression(db, user, key, rules, series, page);
    return history && { table, available: !!catalog, ...history };
  }
  tables.sort((a, b) => (a.place ?? Infinity) - (b.place ?? Infinity) ||
    a.title.localeCompare(b.title) || a.identity.localeCompare(b.identity));
  const pages = Math.ceil(tables.length / tablesPerPage);
  const current = Math.min(page, Math.max(0, pages - 1));
  return {
    available: !!catalog, page: current, pages, total: tables.length,
    ranked: tables.filter(row => row.place).length,
    tables: tables.slice(current * tablesPerPage, (current + 1) * tablesPerPage),
  };
}
