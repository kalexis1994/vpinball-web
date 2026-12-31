import { clickControl } from './canvas-input';
import { test, expect } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const output = resolve('../target/scripted-tables');
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });
test.describe.configure({ mode: 'parallel' });

const layouts = (process.env.VPW_NIRVANA_LAYOUT ?? '2').split(',').map(Number);
const games = [
  { name: 'opm', zip: process.env.VPW_OPM_ZIP, layout: 0 },
  ...layouts.map(layout => ({ name: 'nirvana', zip: process.env.VPW_NIRVANA_ZIP, layout })),
];
for (const { name, zip, layout } of games) {
  const scenario = layout && layouts.length > 1 ? name + '-' + layout : name;
  test('UltraDMD full game ' + scenario, async ({ page }) => {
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
      if (m.type() === 'error' || /panicked|Init failed|script failed|VBScript error|device lost|validation error|(FlexDMD|PinUp) .*unavailable/i.test(m.text()))
        capture(m.text());
    });
    const screenshot = (stage: string) => page.screenshot({ path: resolve(output, scenario + '-' + stage + '.png') });
    await page.goto('/');
    await clickControl(page.getByRole('button', { name: 'Settings' }));
    await clickControl(page.getByRole('button', { name: 'Content' }));
    const pack = name === 'nirvana' && process.env.VPW_NIRVANA_PACK;
    await page.locator('input[type=file]').setInputFiles(pack ? [resolve(zip!), resolve(pack)] : resolve(zip!));
    const review = page.getByRole('dialog');
    if (pack) {
      const next = review.getByRole('button', { name: /Next layout for nirvanapup/i });
      await expect(next).toBeVisible({ timeout: 45_000 });
      for (let i = 1; i <= 5; i++) {
        await expect(review.getByRole('button', { name: new RegExp('Option ' + i + ' -') })).toBeVisible();
        await clickControl(next);
      }
      for (let i = 1; i < layout; i++) await clickControl(next);
      await expect(review.getByRole('button', { name: new RegExp('Option ' + layout + ' -') })).toBeVisible();
    }
    await clickControl(review.getByRole('button', { name: /Add all/ }), 180_000);
    await expect(review).toHaveCount(0, { timeout: 45_000 });
    await clickControl(page.getByRole('button', { name: 'Library' }));
    await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
    await expect(page.getByRole('button', { name: /^Pause/i })).toBeVisible({ timeout: 60_000 });
    await page.evaluate(async () => (await import('/src/lib/player.ts')).setTelemetry(true));
    let front = false;
    const sample = () => page.evaluate(async ({ name, expectGlass }) => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      const read = (key: string, index?: number) => host.call<number>('scriptNumber', [key, index]);
      const player = await read('CurrentPlayer');
      const [active, remaining, live, score] = await Promise.all([
        read('bGameInPlay'), read('BallsRemaining', player),
        read(name === 'opm' ? 'BallsOnPlayfield' : 'BallsInGame'), read('Score', player),
      ]);
      const stats = async () => JSON.parse(await host.call<string>('scriptDisplayStats'));
      let { flex, flexFrames, panels, composition } = await stats();
      // HUD events rebuild the page between draws. Wait for the composited
      // layers while preserving the script and DMD snapshot from this tick.
      for (let i = 0; expectGlass && !composition.glass && i < 12; i++) {
        await new Promise(resolve => setTimeout(resolve, 40));
        composition = (await stats()).composition;
      }
      const pixels = await host.call<Uint8Array>('displayImage', [128, 32, true]);
      let bright = 0;
      for (let i = 0; i < pixels.length; i += 4)
        if (Math.max(pixels[i], pixels[i+1], pixels[i+2]) > 80) bright++;
      const loop = await (await import('/src/lib/player.ts')).loopStats();
      return { player, active, remaining, live, score, flex, flexFrames, panels, composition, bright, balls: loop?.balls, notice: loop?.notice };
    }, { name, expectGlass: !front && (!!pack || name === 'opm') });
    const history = [];
    const balls = new Set<number>();
    // Nirvana ignores coins while DelayTimer is running. Wait for attract mode.
    await expect.poll(async () => (await sample()).bright, { timeout: 40_000 }).toBeGreaterThan(20);
    if (name === 'opm') await page.waitForTimeout(2500);
    console.log(scenario, 'initial', await sample());
    await screenshot('initial');
    const camera = () => page.evaluate(() => JSON.parse(localStorage.getItem('vpw.settings') ?? '{}').camera);
    const cycle = async (target: string) => {
      await page.keyboard.press('c');
      await expect.poll(camera).toBe(target);
      front = target === 'front';
    };
    const hasMedia = !!pack || name === 'opm';
    const integrated = !!pack && [1, 2, 5].includes(layout);
    if (hasMedia) {
      await cycle('overhead');
      await cycle('front');
      await expect.poll(async () => (await sample()).composition.scoreCount).toBe(0);
      await expect.poll(async () => (await sample()).composition.cabinet?.[0], { timeout: 10_000 }).toBeGreaterThan(2);
      await screenshot('cabinet');
    }
    if (pack) {
      const stillFrames = async () => (await sample()).panels.find((p: { id: number }) => p.id === 14)?.frames;
      await expect.poll(stillFrames).toBeGreaterThan(0);
      const before = await stillFrames();
      await page.keyboard.press('p');
      await expect(page.getByRole('button', { name: /^Resume/i })).toBeVisible();
      await page.keyboard.press('p');
      await expect.poll(stillFrames).toBeGreaterThan(before);
    }
    for (const key of ['5', '5', '1']) {
      await page.keyboard.press(key, { delay: 130 });
      await page.waitForTimeout(400);
    }
    for (let turn = 0; turn < 320; turn++) {
      const state = { ...await sample(), front };
      history.push(state);
      writeFileSync(resolve(output, scenario + '-game.json'), JSON.stringify(history));
      if (state.active && state.remaining > 0 && !balls.has(state.remaining)) {
        console.log(scenario, state);
        balls.add(state.remaining);
        await screenshot('remaining-' + state.remaining);
      }
      if (front && state.score > 0 && state.flex.scene === 'scoreboard' && state.bright > 20) {
        await screenshot('cabinet-score');
        await cycle('perspective');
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
    console.log(scenario, 'final', history.at(-1));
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
    if (hasMedia) {
      const cabinet = history.filter(s => s.front);
      expect(cabinet.every(s => s.composition.scoreCount === 0)).toBe(true);
      expect(cabinet.length).toBeGreaterThan(1);
      expect(cabinet.at(-1).composition.cabinet[0]).toBeGreaterThan(cabinet[0].composition.cabinet[0]);
      expect(cabinet.at(-1).composition.cabinet[1]).toBe(integrated);
      const playing = history.filter(s => s.active && s.live && s.flex.scene === 'scoreboard' && s.bright > 20);
      expect(playing.some(s => s.composition.glass)).toBe(true);
      for (const { composition, front } of playing) {
        if (front) continue;
        expect(composition.scoreCount).toBe(1);
        expect(!!composition.window).toBe(integrated);
        const [x, y, w, h] = composition.score;
        expect(w / h).toBeCloseTo(4);
        expect(composition.glass).toHaveLength(4);
        expect(composition.scoreLast).toBe(true);
        const [gx, gy, gw, gh] = composition.glass;
        if (integrated) {
          // Measured from the opening in the original 1920 x 1080 artwork.
          expect((x - gx) / gw).toBeCloseTo(595 / 1920, 2);
          expect(w / gw).toBeCloseTo(715 / 1920, 2);
          expect((y + h / 2 - gy) / gh).toBeCloseTo(948 / 1080, 2);
        } else {
          expect(composition.window).toBeNull();
          expect(y).toBeGreaterThanOrEqual(gy + gh - 0.01);
        }
      }
    }
    if (pack) {
      const panels = history.at(-1).panels as { id: number; parent: number; frames: number }[];
      expect(panels.find(p => p.id === 2)?.frames).toBeGreaterThan(10);
      expect(history.some(s => s.active && s.live && s.panels.some(
        (p: { id: number; frames: number; clip?: string }) =>
          p.id === 13 && p.frames > 10 && p.clip && !p.clip.startsWith('gameover/')))).toBe(true);
      expect(panels.find(p => p.id === 14)?.frames).toBeGreaterThan(0);
      const topper = panels.find(p => p.id === 12);
      if (layout === 5) expect(topper).toBeUndefined();
      else {
        expect(topper?.parent).toBe([2, 3].includes(layout) ? 0 : 2);
        expect(topper?.frames).toBeGreaterThan(10);
      }
    }
    if (name === 'opm') {
      expect(history.at(-1).flex.videoFrames).toBeGreaterThan(10);
      expect(history.some(s => s.flex.labels.some((label: string) => label.includes('BONUS')))).toBe(true);
    }
  });
}
