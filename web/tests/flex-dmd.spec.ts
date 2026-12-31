import { clickControl } from './canvas-input';
import { test, expect } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const zip = process.env.VPW_GOT_ZIP;
const output = resolve('../target/scripted-tables');
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });

test('Game of Thrones LE plays through all three balls with its FlexDMD project', async ({ page }) => {
  test.skip(!zip, 'Set VPW_GOT_ZIP to the complete local table download.');
  test.setTimeout(600_000);
  mkdirSync(output, { recursive: true });
  const errors = new Set<string>();
  function capture(text: string) {
    if (!errors.has(text) && errors.size < 10) {
      errors.add(text);
      console.error(text.slice(0, 500));
    }
  }
  page.on('pageerror', error => capture(error.message));
  page.on('console', msg => {
    if (msg.type() === 'error' || /panicked|Init failed|script failed|VBScript error|device lost|validation error|missing FlexDMD/i.test(msg.text())) capture(msg.text());
  });
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
  await page.locator('input[type=file]').setInputFiles(resolve(zip!));
  const review = page.getByRole('dialog');
  await clickControl(review.getByRole('button', { name: /Add all/ }), 90_000);
  await expect(review).toHaveCount(0, { timeout: 60_000 });
  await clickControl(page.getByRole('button', { name: 'Library' }));
  await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
  await expect(page.getByRole('button', { name: /^Pause/i })).toBeVisible({ timeout: 75_000 });
  await page.evaluate(async () => (await import('/src/lib/player.ts')).setTelemetry(true));
  const screenshot = (name: string) => page.screenshot({ path: resolve(output, 'got-' + name + '.png') });
  const history: Awaited<ReturnType<typeof readState>>[] = [];
  const balls = new Set<number>();
  const scored = new Set<number>();
  async function readState() {
    return page.evaluate(async () => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      const read = (key: string, index?: number) => host.call<number>('scriptNumber', [key, index]);
      const player = await read('CurrentPlayer');
      const [active, remaining, live, score, lane, mode, match, attract] = await Promise.all([
        read('bGameInPlay'), read('BallsRemaining', player), read('BallsOnPlayfield'), read('Score', player),
        read('bBallInPlungerLane'), read('PlayerMode'), read('bShowMatch'), read('bAttractMode'),
      ]);
      const { flex, flexFrames } = JSON.parse(await host.call<string>('scriptDisplayStats'));
      const pixels = await host.call<Uint8Array>('displayImage', [128, 32, true]);
      let bright = 0;
      for (let i = 0; i < pixels.length; i += 4) if (pixels[i] > 120) bright++;
      const loop = await (await import('/src/lib/player.ts')).loopStats();
      return { player, active, remaining, live, score, lane, mode, match, attract, flex, flexFrames, bright, balls: loop?.balls, notice: loop?.notice };
    });
  }
  async function record() {
    const state = await readState();
    history.push(state);
    writeFileSync(resolve(output, 'got-game.json'), JSON.stringify(history));
    if (history.length === 1 || (state.active && !balls.has(state.remaining)) || history.length % 10 === 0) console.log(JSON.stringify(state));
    if (state.active && state.remaining > 0 && !balls.has(state.remaining)) {
      balls.add(state.remaining);
    }
    if (state.active && state.flex.scene === 'ScoreScene' && state.bright > 30 && state.score > 0 && !scored.has(state.remaining)) {
      scored.add(state.remaining);
      await screenshot('ball-' + (4 - state.remaining));
    }
    expect([...errors]).toEqual([]);
    return state;
  }
  await page.waitForTimeout(3000);
  await screenshot('attract');
  const initial = await record();
  expect(initial.flex.running).toBe(true);
  expect(initial.flex.clips).toBeGreaterThan(0);
  for (const key of ['5', '5', '1']) {
    await page.keyboard.press(key, { delay: 130 });
    await page.waitForTimeout(300);
  }
  for (let turn = 0; turn < 270; turn++) {
    const state = await record();
    if (balls.size && !state.active && !state.match && state.flex.labels.includes('GAME OVER') && state.bright > 30) {
      await screenshot('end');
      break;
    }
    if (state.match) {
      // A successful match can replace GAME OVER with credits after 700 ms.
      await page.waitForTimeout(100);
      continue;
    }
    if (balls.size && !state.active && state.attract) throw new Error('Missed the Game Over display');
    if (!balls.size && turn > 10) throw new Error('The game did not start');
    if (state.active && (state.lane || (state.live && turn % 5 === 0))) await page.keyboard.press('Space', { delay: 970 });
    if (turn === 4 || turn === 6) {
      await page.keyboard.press('z', { delay: 150 });
      await page.keyboard.press('m', { delay: 150 });
    }
    await page.waitForTimeout(1000);
  }
  expect([...balls]).toEqual([3, 2, 1]);
  expect(history.at(-1).active).toBe(0);
  expect(history.at(-1).remaining).toBe(0);
  expect(history.at(-1).flex.labels).toContain('GAME OVER');
  expect(history.some(s => s.match && s.flex.scene === 'match' && s.bright > 30)).toBe(true);
  expect(history.some(s => s.flex.scene === 'choosehouse' && s.bright > 30)).toBe(true);
  expect(scored.size).toBeGreaterThan(0);
  for (const remaining of balls) {
    expect(history.some(s => s.remaining === remaining && s.live > 0 && s.balls > 0)).toBe(true);
  }
  expect(history.at(-1).flexFrames).toBeGreaterThan(30);
  expect(history.at(-1).flex.missingFonts).toBe(0);
  expect(history.some(s => s.score > 0 && s.bright > 30 && s.active)).toBe(true);
});
