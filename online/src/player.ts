import { accounts, googleEnabled, type Bindings } from './auth';

type ProfileChange = { claim: unknown } | { badge: unknown };
const badges = new Set(['bolt', 'robot', 'heart', 'ship']);

function reject(error: string, status: number) {
  return Response.json({ error }, { status });
}

export async function player(request: Request, env: Bindings, change?: ProfileChange) {
  const session = await accounts(env).api.getSession({ headers: request.headers });
  if (!session?.user.emailVerified) {
    return Response.json({ signedIn: false, google: googleEnabled(env) }, { status: 401 });
  }
  const id = session.user.id;
  if (change && 'claim' in change) {
    const nickname = change.claim;
    if (typeof nickname !== 'string' || !/^[a-zA-Z0-9_]{3,20}$/.test(nickname) ||
        /^(admin|moderator|support|vpinball|webpinball|system)$/i.test(nickname)) {
      return reject('invalid_nickname', 400);
    }
    // Uniqueness and ownership are enforced in one write, including simultaneous claims.
    await env.DB.prepare('INSERT INTO player_profile (user_id, nickname) VALUES (?, ?) ON CONFLICT DO NOTHING')
      .bind(id, nickname).run();
  } else if (change) {
    if (typeof change.badge !== 'string' || !badges.has(change.badge)) return reject('invalid_badge', 400);
    await env.DB.prepare('UPDATE player_profile SET badge = ? WHERE user_id = ?')
      .bind(change.badge, id).run();
  }
  const profile = await env.DB.prepare('SELECT nickname, badge FROM player_profile WHERE user_id = ?')
    .bind(id).first<{ nickname: string; badge: string }>();
  if (change && 'claim' in change && profile?.nickname !== change.claim) return reject('nickname_unavailable', 409);
  if (!profile && change) return reject('nickname_required', 409);
  if (!profile) return Response.json({ signedIn: true, nickname: null });
  const joined = session.user.createdAt.toISOString().slice(0, 10);
  return Response.json({ signedIn: true, ...profile, joined });
}
