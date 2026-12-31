import { authorized, readJob, reply } from './protocol.mjs';
import { runReplay } from './engine.mjs';
import { downloadBundle } from './storage.mjs';

export function catalogHandler({ rules, tables }) {
  const catalog = { rules, tables: tables.map(({ table, title }) => ({ table, title })) };
  return (request, response) => {
    if (!authorized(request.headers, process.env.REPLAY_TOKEN)) return reply(response, 403);
    if (request.method !== 'GET') return reply(response, 405);
    reply(response, 200, catalog);
  };
}

export function verificationHandler(manifest, engine) {
  const bundles = new Map(manifest.tables.map(entry => [entry.table, entry]));
  let busy = false;
  return async (request, response) => {
    if (!authorized(request.headers, process.env.REPLAY_TOKEN)) return reply(response, 403);
    if (request.method !== 'POST') return reply(response, 405);
    // Fluid Compute may deliver overlapping requests to one instance.
    // Cloudflare owns the durable queue and retries temporary failures.
    if (busy || manifest.rules !== engine.rules) return reply(response, 503);
    busy = true;
    try {
      const { job, status } = await readJob(request, engine.rules, bundles);
      if (!job) return reply(response, status);
      const bytes = await downloadBundle(bundles.get(job.table), process.env);
      const game = await runReplay(engine, { ...job, bytes });
      reply(response, 200, { game });
    } catch {
      reply(response, 503);
    } finally {
      busy = false;
    }
  };
}
