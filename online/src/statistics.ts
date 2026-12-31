import { accounts, digest, type Bindings } from './auth';
import { competition } from './competition';
import { catalog } from './replays/verifier';

const pageSize = 5;
type Payload = Record<string, unknown>;

function invalid() {
  return Response.json({ error: 'invalid_game' }, { status: 400 });
}

async function save(db: D1Database, user: string, body: Payload) {
  const { id, table, title, outcome, durationMs, score } = body;
  if (typeof id !== 'string' || !/^[0-9a-f-]{36}$/.test(id) ||
      typeof table !== 'string' || !/^[0-9a-f]{64}$/.test(table) ||
      typeof title !== 'string' || !title.trim() || title.length > 100 || /[\u0000-\u001f]/.test(title) ||
      typeof durationMs !== 'number' || !Number.isInteger(durationMs) || durationMs < 1 || durationMs > 86400000 ||
      (outcome !== 'finished' && outcome !== 'quit' && outcome !== 'session') ||
      (score !== null && (outcome !== 'finished' || typeof score !== 'number' ||
        !Number.isSafeInteger(score) || score <= 0))) return invalid();
  await db.prepare(`INSERT INTO player_game (user_id, game_id, table_key, title, duration_ms, outcome, score)
    VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(user_id, game_id) DO NOTHING`)
    .bind(user, id, table, title.trim(), durationMs, outcome, score).run();
  return Response.json({ ok: true });
}

export async function statistics(request: Request, env: Bindings, body?: Payload) {
  const session = await accounts(env).api.getSession({ headers: request.headers });
  if (!session?.user.emailVerified) return Response.json({}, { status: 401 });
  const user = session.user.id;
  // A different account may have signed in from another tab during a game.
  const owner = await digest(env.BETTER_AUTH_SECRET, 'game-owner', user);
  if (body) {
    if (body.owner !== owner) return Response.json({}, { status: 403 });
    return save(env.DB, user, body);
  }
  const params = new URL(request.url).searchParams;
  const view = params.get('view') ?? 'history';
  if (view === 'owner') return Response.json({ owner });
  const page = Number(params.get('page') ?? 0);
  if (!Number.isSafeInteger(page) || page < 0 || page > 1_000_000) return invalid();
  if (view === 'competition') {
    const identity = params.get('identity');
    const mode = params.get('mode') ?? 'personal';
    if ((identity !== null && !/^[0-9a-f]{64}$/.test(identity)) ||
        (mode !== 'personal' && mode !== 'ranked')) return invalid();
    const active = env.REPLAY_JOBS ? await catalog(env).catch(() => null) : null;
    const result = await competition(env.DB, user, active, page, identity, mode);
    return result ? Response.json(result) : Response.json({}, { status: 404 });
  }
  if (view !== 'history' && view !== 'records') return invalid();
  const query = view === 'history'
    ? `SELECT title, score, duration_ms AS durationMs, outcome, date(ended_at, 'unixepoch') AS day
       FROM player_game WHERE user_id = ? ORDER BY ended_at DESC, rowid DESC`
    : `SELECT title, score, date(ended_at, 'unixepoch') AS day FROM (
         SELECT title, score, ended_at, table_key,
           row_number() OVER (PARTITION BY table_key ORDER BY score DESC, ended_at, rowid) AS rank
         FROM player_game WHERE user_id = ? AND score IS NOT NULL
       ) WHERE rank = 1 ORDER BY title COLLATE NOCASE, table_key`;
  const [totals, rows] = await env.DB.batch<Record<string, unknown>>([
    env.DB.prepare(`SELECT count(*) AS entries, coalesce(sum(duration_ms), 0) AS durationMs,
      count(DISTINCT CASE WHEN score IS NOT NULL THEN table_key END) AS records
      FROM player_game WHERE user_id = ?`).bind(user),
    env.DB.prepare(query + ' LIMIT ? OFFSET ?').bind(user, pageSize, page * pageSize),
  ]);
  return Response.json({ ...totals.results[0], view, page, pageSize, rows: rows.results });
}
