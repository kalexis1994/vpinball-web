import { accounts, type Bindings } from './auth';
import { submit } from './replays/jobs';
import { catalog } from './replays/verifier';

type Body = Record<string, unknown>;
const fail = (status: number, error: string) => Response.json({ error }, { status });

export async function rankings(request: Request, env: Bindings, body?: Body) {
  if (!env.REPLAY_JOBS) return fail(404, 'unavailable');
  const session = await accounts(env).api.getSession({ headers: request.headers });
  if (!session?.user.emailVerified) return fail(401, 'sign_in');
  const user = session.user.id;
  if (body?.action === 'submit') return submit(env, user, body);
  const { rules, tables } = await catalog(env);
  const table = body ? body.table : new URL(request.url).searchParams.get('table');
  if (!table && !body) return Response.json({ tables });
  if (typeof table !== 'string' || !tables.some(t => t.table === table)) return fail(400, 'unknown_table');
  if (body) {
    if (body.action !== 'start') return fail(400, 'invalid_action');
    const ticket = crypto.randomUUID();
    const seed = crypto.getRandomValues(new Uint32Array(1))[0] || 1;
    const issued = await env.DB.prepare(`INSERT INTO ranked_game (ticket, user_id, table_key, rules, seed)
      SELECT ?, user_id, ?, ?, ? FROM player_profile WHERE user_id = ?
      AND (SELECT count(*) FROM ranked_game WHERE user_id = ? AND issued > unixepoch()-60) < 5`)
      .bind(ticket, table, rules, seed, user, user).run();
    if (!issued.meta.changes) return fail(429, 'start_limit');
    return Response.json({ ticket, seed });
  }
  const rows = await env.DB.prepare(`WITH best AS (
      SELECT user_id, max(score) AS score FROM ranked_game
      WHERE table_key = ? AND rules = ? AND status = 'verified'
        AND (review_reason IS NULL OR released_at IS NOT NULL) GROUP BY user_id
    ), placed AS (SELECT *, rank() OVER (ORDER BY score DESC) AS place FROM best)
    SELECT place, nickname, score, user_id = ? AS mine FROM placed JOIN player_profile USING (user_id)
    ORDER BY score DESC, nickname LIMIT 10`).bind(table, rules, user).all();
  const latest = await env.DB.prepare(`SELECT CASE
    WHEN verification_failed THEN 'unavailable'
    WHEN review_reason IS NOT NULL AND released_at IS NULL THEN 'review'
    ELSE status END AS result FROM ranked_game WHERE table_key = ? AND rules = ?
    AND user_id = ? AND status <> 'open' ORDER BY issued DESC, rowid DESC LIMIT 1`)
    .bind(table, rules, user).first<string>('result');
  return Response.json({ rows: rows.results, latest });
}
