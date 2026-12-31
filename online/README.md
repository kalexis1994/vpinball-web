# VPINBALL web accounts

The Rust launcher owns the account screen. The browser bridge handles the OS keyboard, fetch and the Google redirect. The Cloudflare Worker uses Better Auth, D1 and Email Service. No account is needed for local play. The Android host does not enable this capability. See [the security review](../docs/account-security.md).

## Local development

Use Node 24 and build the web player's WASM as described in the root README.
From the repository root in PowerShell, initialize the local database and create a development secret once.

```powershell
Set-Location online
npm ci
node -e "require('fs').writeFileSync('.dev.vars','BETTER_AUTH_SECRET='+require('crypto').randomBytes(48).toString('base64url')+'\n',{flag:'wx'})"
npm run migrate
npm run dev
```

In another shell at the repository root run the player.

```powershell
Set-Location web
$env:VITE_ONLINE='true'
npm run dev -- --host 127.0.0.1 --port 8091 --strictPort
```

Use http://127.0.0.1:8091 and select **Online**. Wrangler simulates mail locally under `online/.wrangler/tmp/email`. Use test addresses only. Never enable remote mail bindings for tests. To test a real Google consent screen locally, set both Google variables in the ignored `.dev.vars` and register the exact callback `http://127.0.0.1:8091/api/auth/callback/google`.

## Tests

With only the local Worker running, use `npm run check` and `npm test` from this folder. The tests use a simulated inbox and a local D1 instance. The Google URL test requires a configured provider. To exercise this branch without contacting Google, run an additional local Worker with placeholder credentials and set `VPW_WORKER_PORT=8788` for the API tests.

```powershell
npx wrangler dev --config wrangler.jsonc --local --port 8788 --var GOOGLE_CLIENT_ID:local-test.apps.googleusercontent.com --var GOOGLE_CLIENT_SECRET:local-test-only
```

From the web folder, with port 8091 free or running the local online build, and the local Worker on 8787, run

```powershell
$env:VITE_ONLINE='true'
$env:VPW_TEST_PORT='8091'
npx playwright test online.spec.ts --workers=1
```

Run the two suites sequentially. They share the simulated inbox and database. Repeating both within one minute can correctly trigger throttling. The default web build omits the Online entry.

## Personal statistics

Sign in before opening a library table. **Online → Statistics** shows private history and personal
bests. The clock counts simulated milliseconds during play. No score is inferred from the display,
the previous game or the machine's high score. The game uses the same [firmware maps and attribution](../tools/autoplay.md)
as the simulator, including data adapted from [Pinball Memory Maps](https://github.com/tomlogic/pinball-memory-maps)
under [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/).

- A mapped single-player game needs motion on each numbered ball and a valid final score to earn a best.
  Finished games and early exits with no reliable score still contribute time.
- For unmapped firmware and script-only tables, Start followed by upper-playfield motion enables a
  timed session until Quit. Multiple games and idle time within that session cannot be separated.
- Each bundle digest has its own records. Loose files use the reviewed edition when available and
  otherwise the local library entry. The history shows the title saved at play time. Dates are UTC.
- Finish or use Quit to save. A closed tab, expired login or prolonged outage can lose unsaved results.
  There is no offline upload queue. The default offline build sends no history.

Set `VPW_HISTORY_F14` to an F-14 bundle with embedded firmware to exercise the live browser path.
For accelerated runs compare `personal_games` against `game_state` in the autoplay report.

## Cloudflare preflight

Local commands explicitly use `wrangler.jsonc` with a loopback origin and a placeholder database ID.
The separate `cloudflare.config.ts` targets the existing D1 database and restricts the sender to
`login@mail.webpinball.com`. It declares secret names only and has no public route, workers.dev
endpoint or preview URLs.

After installing dependencies, run this from the repository root in PowerShell with an authenticated
Cloudflare CLI. Resolve the existing database before entering `online`, where the CLI loads the config.

```powershell
$databases = @(cf d1 list --name vpw-accounts | ConvertFrom-Json | ForEach-Object { $_ } | Where-Object name -eq 'vpw-accounts')
if ($databases.Count -ne 1) { throw 'Expected exactly one vpw-accounts database' }
$env:VPW_D1_ID = $databases[0].uuid
npm --prefix online run check:cloudflare
```

This builds the Worker with provisioning disabled and performs a dry run. It does not upload code,
set secrets, deliver email or prove that Google sign-in works.

## Production checklist

- Review remote D1 migrations and confirm the sending domain is ready. Only at rollout, serve the player at `https://webpinball.com/` and route `webpinball.com/api/*` to the Worker.
- GitHub Pages alone cannot route the API. A Cloudflare-fronted custom hostname with same-origin API routing is one option. Plan library export and reimport before changing origins, since IndexedDB is origin-specific. Keep the current offline build available.
- Provision a fresh random production `BETTER_AUTH_SECRET`, `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` through Cloudflare Worker secrets. Never put them in Vite variables. Register the Google web OAuth client with the exact callback `https://webpinball.com/api/auth/callback/google`. Configure the consent screen, privacy notice and authorized users.
- Configure [Cloudflare Email Sending](https://developers.cloudflare.com/email-service/get-started/send-emails/). [Free accounts are limited to verified recipients](https://developers.cloudflare.com/changelog/post/2026-11-24-email-sending-workers-free/). Confirm plan and budget before enabling delivery to arbitrary players.
- Build the web client with `VITE_ONLINE=true`. Exclude API paths from CDN caching and redact callback queries and sensitive headers in logs. Verify both real providers, cookie flags, revoked sessions and offline launch on a staging hostname before public rollout. No automatic deployment is configured here.
