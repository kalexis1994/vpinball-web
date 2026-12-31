import { accounts, type Bindings } from './auth';

type Body = Record<string, unknown>;
type Catalog = { rules: string; tables: { table: string; title: string }[] };
type Result = { game: { score: number; durationMs: number; outcome: string } | null };
const fail = (status: number, error: string) => Response.json({ error }, { status });
const controls = new Set(['Digit1', 'Digit5', 'KeyZ', 'KeyM', 'Space', 'ArrowLeft', 'ArrowRight',
  'ArrowUp', 'ShiftLeft', 'ShiftRight']);

async function verifier<T>(body?: Body): Promise<T> {
  const result = await fetch('http://127.0.0.1:8790/' + (body ? 'verify' : 'tables'), {
    method: body ? 'POST' : 'GET', redirect: 'manual',
    headers: { 'X-Replay-Protocol': '1', 'Content-Type': 'application/json' },
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(body ? 365_000 : 3000),
  });
  if (!result.ok) throw new Error('Verifier unavailable');
  return result.json<T>();
}

function validReplay(data: unknown): boolean {
  const { ticks, events } = (data ?? {}) as Body;
  if (typeof ticks !== 'number' || !Number.isInteger(ticks) || ticks < 1 || ticks > 900_000 ||
      !Array.isArray(events) || !events.length || events.length > 8192) return false;
  let previous = 0;
  let started = false;
  for (const event of events) {
    if (!Array.isArray(event) || event.length !== 3) return false;
    const [tick, key, value] = event;
    if (!Number.isInteger(tick) || tick < previous || tick >= ticks) return false;
    previous = tick;
    if (key === 'pull') {
      if (typeof value !== 'number' || !(value >= 0 && value <= 1)) return false;
    } else if (key === 'release' || key === 'reset') {
      if (value !== null) return false;
    } else if (!controls.has(key) || typeof value !== 'boolean') return false;
    if (key === 'Digit1' && value === true) started = true;
  }
  return started;
}

async function submit(db: D1Database, user: string, body: Body) {
  const { ticket, replay, score, durationMs } = body;
  if (typeof ticket !== 'string' || ticket.length !== 36 || !validReplay(replay) ||
      typeof score !== 'number' || !Number.isSafeInteger(score) || score <= 0 ||
      typeof durationMs !== 'number' || !Number.isInteger(durationMs) || durationMs <= 0 ||
      durationMs > 900_000) return fail(400, 'invalid_replay');
  // A conditional update admits one request even across multiple tabs or Worker instances.
  const match = await db.prepare(`UPDATE ranked_game SET status = 'verifying'
    WHERE ticket = ? AND user_id = ? AND status = 'open' AND issued >= unixepoch() - 1800
    RETURNING table_key AS 'table', seed, rules AS version`)
    .bind(ticket, user).first<{ table: string; seed: number; version: string }>();
  if (!match) return fail(409, 'invalid_ticket');
  let result: Result;
  try {
    result = await verifier<Result>({ ...match, replay });
  } catch {
    await db.prepare("UPDATE ranked_game SET status = 'open' WHERE ticket = ? AND status = 'verifying'")
      .bind(ticket).run();
    return fail(503, 'verifier_unavailable');
  }
  const game = result.game;
  if (!game || game.outcome !== 'finished' || game.score !== score || game.durationMs !== durationMs ||
      game.score <= 0 || game.durationMs <= 0) {
    await db.prepare("UPDATE ranked_game SET status = 'rejected' WHERE ticket = ?").bind(ticket).run();
    return fail(422, 'replay_mismatch');
  }
  await db.prepare("UPDATE ranked_game SET status = 'verified', score = ?, duration_ms = ? WHERE ticket = ?")
    .bind(game.score, game.durationMs, ticket).run();
  return Response.json({ verified: true, score: game.score });
}

export async function rankings(request: Request, env: Bindings, body?: Body) {
  // The loopback verifier is intentionally unavailable on deployed Workers.
  if (env.PLAYER_ORIGIN !== 'http://127.0.0.1:8091') return fail(404, 'unavailable');
  const session = await accounts(env).api.getSession({ headers: request.headers });
  if (!session?.user.emailVerified) return fail(401, 'sign_in');
  const user = session.user.id;
  if (body?.action === 'submit') return submit(env.DB, user, body);
  const { rules, tables } = await verifier<Catalog>();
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
      WHERE table_key = ? AND rules = ? AND status = 'verified' GROUP BY user_id
    ), placed AS (SELECT *, rank() OVER (ORDER BY score DESC) AS place FROM best)
    SELECT place, nickname, score, user_id = ? AS mine FROM placed JOIN player_profile USING (user_id)
    ORDER BY score DESC, nickname LIMIT 10`).bind(table, rules, user).all();
  const latest = await env.DB.prepare(`SELECT status FROM ranked_game WHERE table_key = ? AND rules = ?
    AND user_id = ? AND status <> 'open' ORDER BY issued DESC, rowid DESC LIMIT 1`)
    .bind(table, rules, user).first<string>('status');
  return Response.json({ rows: rows.results, latest });
}
