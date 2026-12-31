import { accounts, type Bindings } from './auth';
import { submit } from './replays/jobs';
import { catalog } from './replays/verifier';
import { cardStandings, leaderboard, publicProfile } from './standings';

type Body = Record<string, unknown>;
const fail = (status: number, error: string) => Response.json({ error }, { status });

export async function rankings(request: Request, env: Bindings, body?: Body) {
  if (!env.REPLAY_JOBS) return fail(404, 'unavailable');
  const session = await accounts(env).api.getSession({ headers: request.headers });
  if (!session?.user.emailVerified) return fail(401, 'sign_in');
  const user = session.user.id;
  if (body?.action === 'submit') return submit(env, user, body);
  const params = new URL(request.url).searchParams;
  if (!body && params.get('view') === 'player') {
    const nickname = params.get('nickname') ?? '';
    const page = Number(params.get('page') ?? 0);
    if (!/^[a-zA-Z0-9_]{3,20}$/.test(nickname) || !Number.isSafeInteger(page) || page < 0) {
      return fail(400, 'invalid_profile');
    }
    const { rules, tables } = await catalog(env);
    const profile = await publicProfile(env.DB, nickname, rules, tables, page);
    return profile ? Response.json(profile) : fail(404, 'profile_unavailable');
  }
  if (!body && params.get('view') === 'cards') {
    const active = await catalog(env).catch(() => null);
    return Response.json(await cardStandings(env.DB, user, active?.rules ?? '', active?.tables.map(t => t.table) ?? []));
  }
  const { rules, tables } = await catalog(env);
  const table = body ? body.table : params.get('table');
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
  const period = params.get('period') ?? 'all';
  if (!['all', 'month', 'week'].includes(period)) return fail(400, 'invalid_period');
  return Response.json(await leaderboard(env.DB, user, table, rules, period));
}
