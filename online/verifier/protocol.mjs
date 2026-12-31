import { timingSafeEqual } from 'node:crypto';
import { validReplay } from '../src/replays/inputs.ts';

export function authorized(headers, token) {
  if (headers.origin || headers['x-replay-protocol'] !== '1' || !token || token.length < 32) return false;
  const expected = Buffer.from('Bearer ' + token);
  const actual = Buffer.from(headers.authorization ?? '');
  return actual.length === expected.length && timingSafeEqual(actual, expected);
}

export function reply(response, status, body = {}) {
  response.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'private, no-store' });
  response.end(JSON.stringify(body));
}

export async function readJob(request, rules, bundles) {
  const chunks = [];
  let size = 0;
  for await (const chunk of request) {
    size += chunk.length;
    if (size > 270_000) return { status: 413 };
    chunks.push(chunk);
  }
  let data;
  try {
    data = JSON.parse(Buffer.concat(chunks));
  } catch {
    return { status: 400 };
  }
  const { table, seed, replay, version } = data ?? {};
  if (version !== rules || !bundles.has(table) || !Number.isInteger(seed) || seed < 1 ||
      seed > 0xffffffff || !validReplay(replay)) return { status: 400 };
  return { job: { table, seed, replay } };
}
