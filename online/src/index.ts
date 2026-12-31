import { accounts, digest, googleEnabled, type Bindings } from './auth';

function json(data: object, status = 200) {
  return Response.json(data, { status });
}

async function player(request: Request, env: Bindings, nickname?: unknown) {
  const session = await accounts(env).api.getSession({ headers: request.headers });
  if (!session?.user.emailVerified) return json({ signedIn: false, google: googleEnabled(env) }, 401);
  const id = session.user.id;
  if (request.method === 'POST') {
    if (typeof nickname !== 'string' || !/^[a-zA-Z0-9_]{3,20}$/.test(nickname) ||
        /^(admin|moderator|support|vpinball|system)$/i.test(nickname)) {
      return json({ error: 'invalid_nickname' }, 400);
    }
    // Uniqueness and ownership are enforced in one write, including simultaneous claims.
    await env.DB.prepare('INSERT INTO player_profile (user_id, nickname) VALUES (?, ?) ON CONFLICT DO NOTHING')
      .bind(id, nickname).run();
  }
  const current = await env.DB.prepare('SELECT nickname FROM player_profile WHERE user_id = ?')
    .bind(id).first<string>('nickname');
  if (request.method === 'POST' && current !== nickname) return json({ error: 'nickname_unavailable' }, 409);
  return json({ signedIn: true, nickname: current });
}

async function handle(request: Request, env: Bindings) {
  const url = new URL(request.url);
  const path = url.pathname;
  if (env.PLAYER_ORIGIN !== url.origin && url.hostname !== '127.0.0.1') return json({}, 403);
  const source = request.headers.get('cf-connecting-ip') ?? 'local';
  if (!(await env.REQUESTS.limit({ key: source })).success) return json({}, 429);
  if (request.method === 'GET' && path === '/api/player') return player(request, env);
  if (request.method === 'GET' && path === '/api/auth/callback/google' && googleEnabled(env)) {
    const result = await accounts(env).handler(request);
    if (result.headers.get('location')?.startsWith(env.PLAYER_ORIGIN + '/?online=')) return result;
    return Response.redirect(env.PLAYER_ORIGIN + '/?online=error', 303);
  }
  if (request.method !== 'POST') return json({}, 404);
  if (request.headers.get('origin') !== env.PLAYER_ORIGIN) return json({}, 403);
  if (request.headers.get('content-type')?.split(';')[0] !== 'application/json') return json({}, 415);
  if (Number(request.headers.get('content-length') ?? Infinity) > 2048) return json({}, 413);
  const body = await request.json<Record<string, unknown>>().catch(() => null);
  if (!body || typeof body !== 'object') return json({}, 400);
  if (path === '/api/player') return player(request, env, body.nickname);

  // Never proxy arbitrary provider parameters, redirects or additional auth endpoints.
  let payload: object;
  if (path === '/api/auth/sign-in/social' && googleEnabled(env)) {
    payload = {
      provider: 'google', callbackURL: env.PLAYER_ORIGIN + '/?online=1',
      errorCallbackURL: env.PLAYER_ORIGIN + '/?online=error', disableRedirect: true,
    };
  } else if (path === '/api/auth/sign-out') {
    payload = {};
  } else if (path === '/api/auth/email-otp/send-verification-otp' || path === '/api/auth/sign-in/email-otp') {
    const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : '';
    if (email.length > 254 || !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) return json({}, 400);
    if (path === '/api/auth/email-otp/send-verification-otp') {
      const key = await digest(env.BETTER_AUTH_SECRET, 'recipient', email);
      const result = await env.DB.prepare(`
        INSERT INTO email_cooldown VALUES (?, unixepoch())
        ON CONFLICT(recipient_key) DO UPDATE SET sent_at = unixepoch()
        WHERE sent_at <= unixepoch() - 60`).bind(key).run();
      if (!result.meta.changes) return json({}, 429);
      payload = { email, type: 'sign-in' };
    } else {
      if (typeof body.otp !== 'string' || !/^\d{8}$/.test(body.otp)) return json({}, 400);
      payload = { email, otp: body.otp };
    }
  } else return json({}, 404);

  const headers = new Headers(request.headers);
  headers.delete('content-length');
  const result = await accounts(env).handler(new Request(url.origin + path, {
    method: 'POST', headers, body: JSON.stringify(payload),
  }));
  if (!result.ok) return json({}, result.status === 429 ? 429 : result.status >= 500 ? 503 : 400);
  // Return only the redirect or acknowledgement. Tokens and provider profiles stay private.
  const response = json(path.endsWith('/social') ? { url: (await result.json<{url: string}>()).url } : { ok: true });
  for (const cookie of result.headers.getSetCookie()) response.headers.append('Set-Cookie', cookie);
  return response;
}

export default {
  async scheduled(_event, env) {
    await env.DB.batch([
      env.DB.prepare("DELETE FROM email_cooldown WHERE sent_at < unixepoch() - 3600"),
      env.DB.prepare("DELETE FROM rateLimit WHERE lastRequest < (unixepoch() - 86400) * 1000"),
      env.DB.prepare("DELETE FROM verification WHERE expiresAt < strftime('%Y-%m-%dT%H:%M:%fZ','now')"),
      env.DB.prepare("DELETE FROM session WHERE expiresAt < strftime('%Y-%m-%dT%H:%M:%fZ','now')"),
    ]);
  },
  async fetch(request, env) {
    let response: Response;
    try {
      response = await handle(request, env);
    } catch {
      response = json({}, 503);
    }
    const safe = new Response(response.body, response);
    safe.headers.set('Cache-Control', 'private, no-store');
    safe.headers.set('Referrer-Policy', 'no-referrer');
    safe.headers.set('X-Content-Type-Options', 'nosniff');
    return safe;
  },
} satisfies ExportedHandler<Bindings>;
