import type { Bindings } from '../auth';
import { reviewReason } from './automation.ts';
import { validReplay, type Replay } from './inputs.ts';
import { simulate } from './verifier.ts';

type Job = {
  table_key: string; seed: number; rules: string; issued: number; submitted: number;
  claimed_score: number; claimed_duration_ms: number; inputs: string; attempts: number;
};
const maxAttempts = 3;

export async function submit(env: Bindings, user: string, body: Record<string, unknown>) {
  const { ticket, replay, score, durationMs } = body;
  if (typeof ticket !== 'string' || ticket.length !== 36 || !validReplay(replay) ||
      typeof score !== 'number' || !Number.isSafeInteger(score) || score <= 0 ||
      typeof durationMs !== 'number' || !Number.isInteger(durationMs) || durationMs <= 0 ||
      durationMs > replay.ticks) return Response.json({ error: 'invalid_replay' }, { status: 400 });
  const job = crypto.randomUUID();
  const inputs = JSON.stringify({ ticks: replay.ticks, events: replay.events });
  const queued = await env.DB.prepare(`UPDATE ranked_game SET status = 'verifying', job_id = ?,
    inputs = ?, claimed_score = ?, claimed_duration_ms = ?, submitted = unixepoch()
    WHERE ticket = ? AND user_id = ? AND status = 'open' AND issued >= unixepoch() - 1800`)
    .bind(job, inputs, score, durationMs, ticket, user).run();
  if (!queued.meta.changes) return Response.json({ error: 'invalid_ticket' }, { status: 409 });
  // A send can fail after the queue received the message. Never reopen the ticket.
  // The scheduled sweep redelivers durable jobs that did not finish.
  await env.REPLAY_JOBS!.send(job).catch(() => console.warn('Replay awaiting scheduled delivery'));
  return Response.json({ status: 'verifying' }, { status: 202 });
}

const clearInputs = 'inputs = NULL, claimed_score = NULL, claimed_duration_ms = NULL, lease_until = 0';

async function run(env: Bindings, id: string, job: Job) {
  const replay: Replay = JSON.parse(job.inputs);
  const game = await simulate(env, {
    table: job.table_key, version: job.rules, seed: job.seed, replay,
  });
  const valid = game?.outcome === 'finished' && game.score === job.claimed_score &&
    game.durationMs === job.claimed_duration_ms;
  // A mismatch is never eligible for manual release, even if automation was also detected.
  const reason = valid ? reviewReason(replay, (job.submitted - job.issued) * 1000) : null;
  await env.DB.prepare(`UPDATE ranked_game SET status = ?, score = ?, duration_ms = ?,
    review_reason = ?, ${clearInputs}
    WHERE job_id = ? AND status = 'verifying' AND attempts = ?`)
    .bind(valid ? 'verified' : 'rejected', valid ? game.score : null, valid ? game.durationMs : null,
      reason, id, job.attempts).run();
}

// Queues can deliver a message multiple times. Only the current attempt may
// finalize a result, including after a worker crash and an expired lease.
export async function processReplay(env: Bindings, id: string) {
  const job = await env.DB.prepare(`UPDATE ranked_game SET lease_until = unixepoch() + 420,
    attempts = attempts + 1 WHERE job_id = ? AND status = 'verifying'
    AND lease_until <= unixepoch() AND attempts < ?
    RETURNING table_key, seed, rules, issued, submitted, claimed_score, claimed_duration_ms, inputs, attempts`)
    .bind(id, maxAttempts).first<Job>();
  if (!job) return;
  try {
    await run(env, id, job);
  } catch {
    const exhausted = job.attempts >= maxAttempts;
    const update = exhausted
      ? `status = 'rejected', verification_failed = 1, ${clearInputs}`
      : 'lease_until = 0';
    await env.DB.prepare(`UPDATE ranked_game SET ${update}
      WHERE job_id = ? AND status = 'verifying' AND attempts = ?`).bind(id, job.attempts).run();
    if (!exhausted) throw new Error('Retry replay');
  }
}

export async function recoverReplays(env: Bindings) {
  if (!env.REPLAY_JOBS) return;
  await env.DB.prepare(`UPDATE ranked_game SET status = 'rejected', verification_failed = 1, ${clearInputs}
    WHERE status = 'verifying' AND lease_until <= unixepoch()
    AND (attempts >= ? OR submitted < unixepoch() - 3600 OR job_id IS NULL)`).bind(maxAttempts).run();
  const jobs = await env.DB.prepare(`SELECT job_id FROM ranked_game WHERE status = 'verifying'
    AND lease_until <= unixepoch() AND submitted < unixepoch() - 120 ORDER BY submitted LIMIT 50`)
    .all<{ job_id: string }>();
  if (jobs.results.length) await env.REPLAY_JOBS.sendBatch(jobs.results.map(row => ({ body: row.job_id })));
}
