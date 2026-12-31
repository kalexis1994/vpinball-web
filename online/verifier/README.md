# Private replay functions

The Node 24 verifier has two transports. The local listener reads approved VPBs
from disk. The [Vercel Build Output v3](https://vercel.com/docs/build-output-api/primitives)
package provides two authenticated Node functions for the existing Cloudflare
Worker. Both use the same protocol, replay limits, WASM, scripts and worker
thread. The Cloudflare queue owns retries, score comparison, review and D1
writes. The verifier has no account or database credentials.

## Build and exercise locally

The [nine-edition baseline](../benchmarks/baseline.md) reports three cold
verifications per recording with the first implementation.

Use Node 24 and run `npm ci --prefix online` first. Build the web player's
release WASM and wasm-bindgen glue in `web/src/wasm`. Pass only approved,
read-only editions with embedded firmware. Run from the repository root.

```powershell
$tables = Get-ChildItem -LiteralPath $env:VPW_TABLES -Filter '*.vpb' |
    Where-Object Name -Match '^(F-14 |Attack from Mars |Terminator 2 |Circus |Apollo 13 |Medieval Madness )'
$output = Join-Path 'target' ('verifier-' + [guid]::NewGuid())
$inputs = Join-Path $output 'recordings'
node online/verifier/build.mjs $output @($tables.FullName)
if ($LASTEXITCODE) { throw 'Build failed' }
foreach ($table in $tables) {
    node online/benchmarks/record.mjs $table.FullName $inputs
    if ($LASTEXITCODE) { throw 'Incomplete game' }
}
$env:VPW_VERIFIER_RUNS = '3'
node online/benchmarks/verify.mjs $output $inputs @($tables.FullName)
if ($LASTEXITCODE) { throw 'Replay mismatch' }
node online/benchmarks/summarize.mjs "$output/measurements.json" |
    Set-Content -Encoding utf8 "$output/summary.csv"
```

The generator records cabinet inputs against a cold machine. The WPC-95 cases
allow extra time for boot diagnostics before inserting coins. The verifier
checks the sealed recording through both packaged HTTP handlers on loopback
and requires the same score, game duration, first end tick and finished state.
Automated test inputs are never submitted to the leaderboard.

Each measurement runs in a fresh process. Only the private object transport
is simulated, streaming a local VPB in place of R2. Timing starts before
importing the verification handler and includes loading the object, checking
its digest, compiling WASM and running the replay. CPU includes all process
threads. Peak RSS includes the Node runtime and HTTP test client. The time to
create the input recording and the separate catalog request are excluded.
These are host measurements, not production timings or charges.

The estimate uses [Washington DC pricing](https://vercel.com/docs/pricing/regional-pricing/iad1)
and [Fluid Compute billing](https://vercel.com/docs/functions/usage-and-pricing).
It adds CPU hours times USD 0.128, provisioned GB-hours times USD 0.0106
and USD 0.0000006 per invocation. It assumes an otherwise idle 4 GB instance,
before credits. Storage, network, platform startup, retries, Worker and queue
charges are excluded. Check rates again before making a capacity decision.

## Deployment boundary

- The build refuses to overwrite an existing output. Only the generated
  `.vercel/output` belongs in the verifier deployment. Use a separate project.
  The package contains the trusted edition catalog, hashes and runtime, never
  the VPBs, ROMs, recordings, local paths or secrets. Keep the player separate.
- Store permitted objects in a private R2 bucket under `<edition>.vpb`. The
  edition is the 64-character manifest digest in each catalog entry. The build
  also pins each object's complete SHA-256 and length, up to 512 MiB.
- Set `REPLAY_TOKEN` on both sides as described in [verification operations](../verification.md).
  The verifier needs `R2_ACCOUNT_ID`, `R2_BUCKET`, `R2_ACCESS_KEY_ID` and
  `R2_SECRET_ACCESS_KEY` for a dedicated read-only bucket credential. Restrict
  access to the verifier origin and do not log credentials or replay inputs.
- `GET /tables` reads the static catalog without contacting R2. `POST /verify`
  accepts only a matching engine revision and trusted edition. Limit to one
  concurrent machine per instance. A busy instance or unavailable bundle
  returns 503 for the queue to retry. The storage deadline is 45 seconds,
  simulation deadline 300 seconds and configured function duration 360 seconds.
- Before enabling ranked play, confirm the deployed region and 4 GB
  Performance memory setting, validate access from the Worker, measure actual
  usage and configure spending safeguards. Drain pending jobs before replacing
  the rules revision. Building and benchmarking do not deploy or upload data.
