# Ranked verification operations

## Trust boundary

The accounts Worker owns authentication, ticket issuance and ranking eligibility.
One conditional D1 update consumes the player's ticket and records the input log
and claimed result. HTTP 202 means the Worker accepted a job. It does not certify
the score. A submission contains no uploaded scripts, bundles, ROMs or save states.

Only a random job ID goes through [Cloudflare Queues](https://developers.cloudflare.com/queues/platform/limits/).
The input limit exceeds the 128 KB message limit. D1 also makes recovery possible
if the queue send fails. The consumer uses a seven-minute lease and an attempt
counter because [delivery may repeat](https://developers.cloudflare.com/queues/reference/delivery-guarantees/).
The verifier receives the edition digest, server seed, rules revision and controls.
Cloudflare [Workers have a 128 MB memory limit](https://developers.cloudflare.com/workers/platform/limits/).
Run the memory-intensive WASM simulation on a separately provisioned trusted host.
The HTTP service runs one machine at a time and allows two waiting requests.

The consumer retries transient errors up to three total simulation attempts.
Malformed verifier replies, network failures and timeouts cannot award points.
Every ten minutes the scheduled handler recovers up to 50 pending jobs older
than two minutes, skipping live leases. It expires jobs older than an hour once
their lease ends. Terminal writes clear raw inputs and claims. The account keeps
the verified result, seed, timing, attempt count and any screening reason.
Open and rejected tickets expire after two hours. Local Wrangler does not run
cron on its own. Tests exercise recovery using an in-memory database.

## Screening and review

Only complete single-player replays with the exact claimed score and duration
qualify for review or publication. A failure to simulate shows as unavailable.
The ranking query excludes held scores while keeping previous eligible bests.

- `accelerated_clock` compares simulated milliseconds since cold boot with D1
  elapsed time between ticket issue and submission. It allows 10% plus 3 seconds.
  Queue latency and clock values provided by the player do not count.
- `repeating_controls` looks for a repeating pattern of one to four exact
  press intervals and hold lengths across thirteen pulses spanning at least
  six seconds on a flipper or launch switch. It ignores analog travel, key
  repeats while held, credits and simultaneous presses of other switches.
- `continuous_launcher` identifies sustained keyboard launcher cycling across
  the game with no flipper or nudge engagement. It requires 24 presses of at
  least 80 ms over at least 15 seconds, each within four seconds of the last.
  This covers mechanical stops with frame-dependent timing. Analog motion
  samples never count as individual launches.

These are heuristics. Accessibility devices can produce regular timing, and
automated play can look human. Do not infer intent or ban an account from a
flag. Review privately with the player if needed. Raw controls are discarded
even on holds. A subsequent inspection cannot rerun a discarded replay.

With authorized database access, list held attempts and bind the selected job
ID to the release statement only after a manual decision. No player-facing API
may clear the flag. A release keeps the original reason and a timestamp.

```sql
SELECT job_id, table_key, submitted, score, duration_ms, review_reason
FROM ranked_game WHERE status = 'verified'
  AND review_reason IS NOT NULL AND released_at IS NULL;

UPDATE ranked_game SET released_at = unixepoch()
WHERE job_id = ? AND status = 'verified'
  AND review_reason IS NOT NULL AND released_at IS NULL;
```

## Before a future rollout

1. Apply migrations through 0007 to a staging D1 database. Prepare a separate
   `vpw-ranked-replays` queue. The local configuration uses its own queue.
2. Build the [private Vercel functions](verifier/README.md) or provision
   a host with Node 24, the matching WASM build and packaged scripts,
   and a library approved for server use. Pass only trusted, read-only VPBs.
   The host must have no account database access. Avoid logging request
   bodies, authorization headers, ticket IDs and credentials.
3. Use a dedicated high-entropy secret of at least 32 random bytes as
   `REPLAY_TOKEN` on the verifier and as a Worker secret. For self-hosting, run the verifier on
   loopback behind a restricted HTTPS reverse proxy. Preserve Authorization,
   set the upstream Host to `127.0.0.1:8790`, and support a 365-second
   request timeout. Never expose an unauthenticated local listener.
4. Set `VPW_REPLAY_ORIGIN` to the trusted HTTPS origin at configuration time.
   Without it the remote config omits both queue bindings and ranked play.
   Local tests use no external endpoint or real service token.
5. Confirm capacity, latency, plan limits, privacy disclosures, credential
   rotation and the manual review process before enabling public traffic.
   Drain the queue before changing the verifier build or the approved catalog.
