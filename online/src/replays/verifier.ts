import type { Bindings } from '../auth';
import type { Replay } from './inputs';

export type Catalog = { rules: string; tables: { table: string; title: string }[] };
type Game = { score: number; durationMs: number; outcome: string };
type RequestData = { version: string; seed: number; table: string; replay: Replay };

async function call(env: Bindings, data?: RequestData) {
  const headers = new Headers({ 'X-Replay-Protocol': '1', 'Content-Type': 'application/json' });
  let origin = 'http://127.0.0.1:8790';
  if (env.PLAYER_ORIGIN !== 'http://127.0.0.1:8091') {
    if (!env.REPLAY_ORIGIN?.startsWith('https://') || new URL(env.REPLAY_ORIGIN).origin !== env.REPLAY_ORIGIN ||
        !env.REPLAY_TOKEN || env.REPLAY_TOKEN.length < 32) throw new Error('Missing verifier configuration');
    origin = env.REPLAY_ORIGIN;
    headers.set('Authorization', 'Bearer ' + env.REPLAY_TOKEN);
  }
  const response = await fetch(origin + (data ? '/verify' : '/tables'), {
    method: data ? 'POST' : 'GET', redirect: 'manual', headers,
    body: data ? JSON.stringify(data) : undefined,
    signal: AbortSignal.timeout(data ? 365_000 : 3000),
  });
  if (!response.ok) throw new Error('Verifier unavailable');
  return response;
}

export async function catalog(env: Bindings) {
  return (await call(env)).json<Catalog>();
}

export async function simulate(env: Bindings, data: RequestData) {
  const { game } = await (await call(env, data)).json<{ game: Game | null }>();
  if (game !== null && (!game || typeof game.outcome !== 'string' ||
      !Number.isSafeInteger(game.score) || !Number.isSafeInteger(game.durationMs))) {
    throw new Error('Invalid verifier reply');
  }
  return game;
}
