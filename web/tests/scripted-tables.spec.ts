// Exercise complete local VPX downloads whose rules are implemented in script.
import { test, expect } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const output = resolve('../target/scripted-tables');
const fullGame = process.env.VPW_FULL_GAME === '1';
test.describe.configure({ mode: 'parallel' });
const tables = [
  ['jaws', process.env.VPW_JAWS_ZIP],
  ['tna', process.env.VPW_TNA_ZIP],
] as const;
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });

for (const [name, path] of tables) {
  test((fullGame ? 'finish a scripted game ' : 'import and launch a ball without firmware ') + name, async ({ page }) => {
    test.skip(!path, 'Set the path to the local ZIP.');
    test.setTimeout(fullGame ? 600_000 : 180_000);
    mkdirSync(output, { recursive: true });
    const errors = new Set<string>();
    const capture = (text: string) => {
      if (errors.size < 12 && !errors.has(text)) {
        errors.add(text);
        console.log(text.slice(0, 300));
      }
    };
    page.on('pageerror', error => capture(error.message));
    page.on('console', message => {
      const text = message.text();
      if (message.type() === 'error' || /panicked|script failed|VBScript error|device lost|validation error|PinUp .*unavailable/i.test(text))
        capture(text);
    });
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).click();
    await page.getByRole('button', { name: 'Content' }).click();
    const pack = name === 'tna' && process.env.VPW_TNA_PACK;
    await page.locator('input[type=file]').setInputFiles(pack ? [resolve(path!), resolve(pack)] : resolve(path!));
    const review = page.getByRole('dialog');
    await review.getByRole('button', { name: /Add all/ }).click({ timeout: 60_000 });
    await expect(review).toHaveCount(0, { timeout: 45_000 });
    await page.getByRole('button', { name: 'Library' }).click();
    await page.getByRole('button', { name: 'Play', exact: true }).click();
    try {
      const pause = page.getByRole('button', { name: /^Pause/i });
      await pause.or(page.getByText(/Error: the table/)).first().waitFor({ timeout: 55_000 });
      await expect(pause).toBeVisible();
      await page.evaluate(async () => (await import('/src/lib/player.ts')).setTelemetry(true));
      await page.waitForTimeout(3000);
      const initialBalls = await page.evaluate(async () => {
        const loop = await (await import('/src/lib/player.ts')).loopStats();
        return loop?.balls;
      });
      expect(initialBalls).toBe(name === 'jaws' ? 4 : 0);
      for (const key of ['5', '5', '1']) {
        await page.keyboard.press(key, { delay: 130 });
        await page.waitForTimeout(500);
      }
      await page.waitForTimeout(2000);
      for (let i = 0; i < 3; i++) {
        await page.keyboard.press('Space', { delay: 950 });
        await page.waitForTimeout(1100);
        await page.keyboard.press('z', { delay: 150 });
        await page.keyboard.press('m', { delay: 150 });
      }
      const result = await page.evaluate(async () => {
        const loop = await (await import('/src/lib/player.ts')).loopStats();
        const host = await (await import('/src/lib/host.ts')).getHost();
        const dump = JSON.parse(await host.call('telemetryDump', [30, 'scripted']));
        return { loop, dump };
      });
      writeFileSync(resolve(output, name + '.json'), JSON.stringify({ ...result, errors: [...errors] }));
      console.log(name, result.loop?.fps, result.loop?.balls, result.loop?.notice);
      expect(result.loop?.romRunning).toBe(false);
      // Ignore the four captive balls that Jaws creates during Init.
      expect(result.dump.samples.balls.some((balls: number[][]) =>
        balls.slice(initialBalls).some(([, y, , vx, vy]) =>
          y < 1000 && Math.hypot(vx, vy) > 3))).toBe(true);
      expect([...errors]).toEqual([]);
      if (fullGame) {
        const history = [];
        const seen = new Set<number>();
        const count = name === 'jaws' ? 5 : 3;
        for (let turn = 0; turn < 240; turn++) {
          const state = await page.evaluate(async () => {
            const host = await (await import('/src/lib/host.ts')).getHost();
            const read = (key: string, index?: number) => host.call<number>('scriptNumber', [key, index]);
            const player = await read('CurrentPlayer');
            const [active, remaining, live, score] = await Promise.all([
              read('bGameInPlay'), read('BallsRemaining', player), read('BallsOnPlayfield'), read('Score', player),
            ]);
            const display = JSON.parse(await host.call<string>('scriptDisplayStats'));
            return { player, active, remaining, live, score, display };
          });
          history.push(state);
          writeFileSync(resolve(output, name + '-game.json'), JSON.stringify(history));
          if (state.active && !seen.has(state.remaining)) {
            console.log(name, state);
            seen.add(state.remaining);
            await page.screenshot({ path: resolve(output, name + '-' + state.remaining + '.png') });
          }
          if (pack && state.display.clip?.startsWith('dmd_drain/') && state.display.frames > 0) {
            await page.screenshot({ path: resolve(output, name + '-bonus.png') });
          }
          if (!state.active || errors.size) break;
          await page.keyboard.press('Space', { delay: 960 });
          await page.waitForTimeout(1000);
        }
        expect([...errors]).toEqual([]);
        expect([...seen].filter(n => n > 0)).toEqual(Array.from({ length: count }, (_, i) => count - i));
        expect(history.at(-1)?.active).toBe(0);
        expect(history.at(-1)?.remaining).toBe(0);
        expect(history.some(state => state.score > 0)).toBe(true);
        if (name === 'jaws') {
          expect(history.at(-1)?.display.updates).toBeGreaterThan(0);
          expect(history.at(-1)?.display.completed).toBeGreaterThan(0);
        } else {
          expect(history.some(state => state.display.captions > 0)).toBe(true);
          if (pack) {
            expect(history.some(s => s.display.labels > 0 && s.display.page === 1)).toBe(true);
            expect(history.at(-1)?.display.frames).toBeGreaterThan(30);
            expect(history.some(s => s.display.clip?.startsWith('dmd_camera/'))).toBe(true);
            expect(history.some(s => s.display.clip?.startsWith('dmd_drain/'))).toBe(true);
          }
        }
      }
    } finally {
      await page.screenshot({ path: resolve(output, name + '.png') });
    }
  });
}
