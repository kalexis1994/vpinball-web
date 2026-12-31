import { clickControl } from './canvas-input';
// Opt-in visual captures use the local library and a fresh browser context per table.
// VPW_VISUAL_TABLES=/path/to/tables VPW_BROWSER_CHANNEL=chrome npm test -- visual-corpus
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test } from '@playwright/test';
import { startF14Game } from './f14-game';

const library = process.env.VPW_VISUAL_TABLES;
const run = process.env.VPW_VISUAL_RUN ?? 'latest';
const output = resolve('../target/visual-audit', run);
const tables = library ? readdirSync(library).filter(name => /\.vpb$/i.test(name)).sort() : [];

test.use({ viewport: { width: 480, height: 850 }, launchOptions: { args: ['--enable-gpu'] } });

for (const [index, file] of tables.entries()) {
  const id = String(index + 1).padStart(2, '0');
  test(`visual audit ${id} ${file}`, async ({ page }) => {
    test.setTimeout(300_000);
    mkdirSync(output, { recursive: true });
    const errors: string[] = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => {
      if (/exceeds the max buffer|device lost|validation error/i.test(message.text()) && errors.length < 10)
        errors.push(message.text().slice(0, 400));
    });
    await page.goto('/');
    await clickControl(page.getByRole('button', { name: 'Settings' }));
    await clickControl(page.getByRole('button', { name: 'Content' }));
    await page.locator('input[type=file]').setInputFiles(resolve(library!, file));
    const review = page.getByRole('dialog');
    await clickControl(review.getByRole('button', { name: /Add all/ }), 60_000);
    await expect(review).toHaveCount(0, { timeout: 30_000 });
    await clickControl(page.getByRole('button', { name: 'Library' }));
    await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
    await page.getByRole('button', { name: /^Pause/i }).waitFor({ timeout: 150_000 });
    const snapshot = async (label: string) => {
      await page.waitForTimeout(350);
      await page.screenshot({ path: resolve(output, id + '-' + label + '.png') });
    };
    const stats = () => page.evaluate(async () => {
      const { loopStats } = await import('/src/lib/player.ts');
      const state = await loopStats();
      return state && { rom: state.romName, running: state.romRunning, fps: state.fps };
    });
    await expect.poll(async () => (await stats())?.fps ?? 0, { timeout: 30_000 }).toBeGreaterThan(0);
    for (const view of ['front', 'perspective', 'overhead'] as const) {
      await page.evaluate(async view => {
        const player = await import('/src/lib/player.ts');
        await player.setCameraView(view);
      }, view);
      await snapshot(view);
    }
    if ((await stats())?.rom === 'f14_l1') {
      // The ROM can disable the flipper solenoids in attract mode.
      await startF14Game(page);
      await snapshot('rest');
      await page.keyboard.down('z');
      await snapshot('left');
      await page.keyboard.up('z');
      await snapshot('released');
    }
    await page.setViewportSize({ width: 960, height: 540 });
    await page.evaluate(async () => (await import('/src/lib/player.ts')).setCameraView('front'));
    await snapshot('desktop');
    const finalStats = await stats();
    if (!finalStats) throw new Error('The player stopped before the final capture.');
    const record = { id, file, ...finalStats, errors };
    writeFileSync(resolve(output, id + '.json'), JSON.stringify(record, null, 2));
    expect(errors).toEqual([]);
    expect(record.rom && !record.running).toBeFalsy();
  });
}
