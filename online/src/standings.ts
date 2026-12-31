// History can include ordinary games or a higher score pending review. Public
// placement always comes from one eligible result per player and edition.
export const eligible = "status = 'verified' AND (review_reason IS NULL OR released_at IS NOT NULL)";
type Standing = { place: number; nickname: string; score: number; mine: number; gap: number | null };

// Calendar periods use the server's UTC receipt date. A delayed verification
// or manual release still belongs to the original submission period.
export function periodStart(period: string, now = new Date()) {
  if (period === 'all') return 0;
  const day = period === 'month' ? 1 : now.getUTCDate() - (now.getUTCDay() + 6) % 7;
  return Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), day) / 1000;
}

export async function leaderboard(db: D1Database, user: string, table: string, rules: string, period = 'all') {
  const start = periodStart(period);
  const standings = db.prepare(`WITH best AS (
      SELECT user_id, max(score) AS score FROM ranked_game
      WHERE table_key = ? AND rules = ? AND coalesce(submitted, issued) >= ? AND ${eligible} GROUP BY user_id
    ), placed AS (
      SELECT nickname, score, user_id = ? AS mine,
        rank() OVER (ORDER BY score DESC) AS place,
        row_number() OVER (ORDER BY score DESC, nickname) AS position,
        min(score) OVER (ORDER BY score DESC GROUPS BETWEEN 1 PRECEDING AND 1 PRECEDING) - score AS gap
      FROM best JOIN player_profile USING (user_id)
    )
    SELECT place, nickname, score, mine, gap FROM placed
    WHERE position <= 10 OR mine ORDER BY position`).bind(table, rules, start, user);
  const latest = db.prepare(`SELECT CASE
    WHEN verification_failed THEN 'unavailable'
    WHEN review_reason IS NOT NULL AND released_at IS NULL THEN 'review'
    ELSE status END AS result FROM ranked_game WHERE table_key = ? AND rules = ?
    AND user_id = ? AND status <> 'open' AND coalesce(submitted, issued) >= ?
    ORDER BY coalesce(submitted, issued) DESC, rowid DESC LIMIT 1`)
    .bind(table, rules, user, start);
  const [scores, status] = await db.batch([standings, latest]);
  const rows = scores.results as Standing[];
  const mine = rows.find(row => row.mine);
  return {
    period,
    rows: rows.slice(0, 10).map(({ place, nickname, score, mine }) => ({ place, nickname, score, mine })),
    personal: mine ? { place: mine.place, score: mine.score, gap: mine.gap } : null,
    latest: (status.results[0] as { result: string } | undefined)?.result ?? null,
  };
}

type PrivateBest = { identity: string; title: string; best: number };
type CompetitiveBest = { edition: string; score: number | null; place: number | null; pending: number };

export async function playerStandings(db: D1Database, user: string, rules: string, editions: string[],
  filter?: { identity: string; edition?: string }) {
  // SQLite takes the title from a row containing the single max() aggregate.
  const history = db.prepare(`SELECT table_key AS identity, title, max(score) AS best FROM player_game
    WHERE user_id = ? AND score IS NOT NULL ${filter ? 'AND table_key = ?' : ''} GROUP BY table_key`)
    .bind(user, ...(filter ? [filter.identity] : []));
  const competitive = db.prepare(`WITH personal AS (
      SELECT table_key, max(CASE WHEN ${eligible} THEN score END) AS score,
        max(status = 'verifying') AS pending FROM ranked_game
      WHERE user_id = ? AND rules = ? AND status IN ('verified', 'verifying')
        ${filter ? 'AND table_key = ?' : ''} GROUP BY table_key
    )
    SELECT p.table_key AS edition, p.score, p.pending,
      CASE WHEN p.score IS NOT NULL THEN 1 + (
        SELECT count(DISTINCT user_id) FROM ranked_game
        WHERE table_key = p.table_key AND rules = ? AND ${eligible} AND score > p.score
      ) END AS place FROM personal p`).bind(user, rules, ...(filter ? [filter.edition ?? ''] : []), rules);
  const [records, scores] = await db.batch([history, competitive]);
  const active = new Set(editions);
  return {
    records: records.results as PrivateBest[],
    scores: (scores.results as CompetitiveBest[]).filter(row => active.has(row.edition)),
  };
}

export async function cardStandings(db: D1Database, user: string, rules: string, editions: string[]) {
  const { records, scores } = await playerStandings(db, user, rules, editions);
  return { records: records.map(({ identity, best }) => ({ identity, best })), editions, scores };
}
