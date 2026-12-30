import { test, expect } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const output = resolve('../target/scripted-tables');
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });
test.describe.configure({ mode: 'parallel' });

for (const [name, zip] of [['opm', process.env.VPW_OPM_ZIP], ['nirvana', process.env.VPW_NIRVANA_ZIP]] as const) {
  test('UltraDMD full game ' + name, async ({ page }) => {
    test.skip(!zip, 'Provide a local table ZIP with its UltraDMD folder.');
    test.setTimeout(540_000);
    mkdirSync(output, { recursive: true });
    const errors = new Set<string>();
    const capture = (text: string) => {
      if (errors.size < 12 && !errors.has(text)) {
        errors.add(text);
        console.error(name, text.slice(0, 450));
      }
    };
    page.on('pageerror', e => capture(e.message));
    page.on('console', m => {
      if (m.type() === 'error' || /panicked|Init failed|script failed|VBScript error|device lost|validation error|FlexDMD .*unavailable/i.test(m.text()))
        capture(m.text());
    });
    const screenshot = (stage: string) => page.screenshot({ path: resolve(output, name + '-' + stage + '.png') });
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).click();
    await page.getByRole('button', { name: 'Content' }).click();
    await page.locator('input[type=file]').setInputFiles(resolve(zip!));
    const review = page.getByRole('dialog');
    await review.getByRole('button', { name: /Add all/ }).click({ timeout: 60_000 });
    await expect(review).toHaveCount(0, { timeout: 45_000 });
    await page.getByRole('button', { name: 'Library' }).click();
    await page.getByRole('button', { name: 'Play', exact: true }).click();
    await expect(page.getByRole('button', { name: /^Pause/i })).toBeVisible({ timeout: 60_000 });
    await page.evaluate(async () => (await import('/src/lib/player.ts')).setTelemetry(true));
    const sample = () => page.evaluate(async name => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      const read = (key: string, index?: number) => host.call<number>('scriptNumber', [key, index]);
      const player = await read('CurrentPlayer');
      const [active, remaining, live, score] = await Promise.all([
        read('bGameInPlay'), read('BallsRemaining', player),
        read(name === 'opm' ? 'BallsOnPlayfield' : 'BallsInGame'), read('Score', player),
      ]);
      const { flex, flexFrames } = JSON.parse(await host.call<string>('scriptDisplayStats'));
      const pixels = await host.call<Uint8Array>('displayImage', [128, 32, true]);
      let bright = 0;
      for (let i = 0; i < pixels.length; i += 4)
        if (Math.max(pixels[i], pixels[i+1], pixels[i+2]) > 80) bright++;
      const loop = await (await import('/src/lib/player.ts')).loopStats();
      return { player, active, remaining, live, score, flex, flexFrames, bright, balls: loop?.balls, notice: loop?.notice };
    }, name);
    const history = [];
    const balls = new Set<number>();
    // Nirvana ignores coins while DelayTimer is running. Wait for attract mode.
    await expect.poll(async () => (await sample()).bright, { timeout: 40_000 }).toBeGreaterThan(20);
    if (name === 'opm') await page.waitForTimeout(2500);
    console.log(name, 'initial', await sample());
    await screenshot('initial');
    for (const key of ['5', '5', '1']) {
      await page.keyboard.press(key, { delay: 130 });
      await page.waitForTimeout(400);
    }
    for (let turn = 0; turn < 320; turn++) {
      const state = await sample();
      history.push(state);
      writeFileSync(resolve(output, name + '-game.json'), JSON.stringify(history));
      if (state.active && state.remaining > 0 && !balls.has(state.remaining)) {
        console.log(name, state);
        balls.add(state.remaining);
        await screenshot('remaining-' + state.remaining);
      }
      if (errors.size || (!balls.size && turn > 12) || (balls.size && !state.active)) break;
      await page.keyboard.press('Space', { delay: 930 });
      if (turn === 4 || turn === 6) {
        await page.keyboard.press('z', { delay: 150 });
        await page.keyboard.press('m', { delay: 150 });
      }
      await page.waitForTimeout(600);
    }
    await screenshot('end');
    console.log(name, 'final', history.at(-1));
    expect([...errors]).toEqual([]);
    expect([...balls]).toEqual([3, 2, 1]);
    for (const remaining of balls) {
      expect(history.some(s => s.remaining === remaining && s.live > 0 && s.balls > 0)).toBe(true);
    }
    expect(history.at(-1)).toMatchObject({ active: 0, remaining: 0, balls: 0 });
    expect(history.some(s => s.score > 0)).toBe(true);
    expect(history.some(s => s.score > 0 && s.flex.scene === 'scoreboard'
      && s.flex.labels[0] === s.score.toLocaleString('en-US') && s.bright > 20)).toBe(true);
    expect(history.every(s => s.flex.running && !s.flex.missingFonts)).toBe(true);
    expect(history.at(-1).flex.clips).toBeGreaterThan(0);
    expect(history.at(-1).flexFrames).toBeGreaterThan(10);
    if (name === 'opm') {
      expect(history.at(-1).flex.videoFrames).toBeGreaterThan(10);
      expect(history.some(s => s.flex.labels.some((label: string) => label.includes('BONUS')))).toBe(true);
    }
  });
}
