import { clickControl } from './canvas-input';
// Import each staged bundle alone. The original library supplies expectations only.
import { expect, test, type Page } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { addFiles, openContent } from './bundle-import';
import { cancelledPreview, capturePreview } from './cabinet-captures';
import { observePlayer } from './offline-media-game';
import type { Loop } from '../src/lib/hostShared';

const originals = process.env.VPW_MIGRATION_ORIGINALS;
const bundles = process.env.VPW_MIGRATION_BUNDLES;
const shots = process.env.VPW_CABINET_SHOTS;
const tool = resolve('../target/release/vpw-package' + (process.platform === 'win32' ? '.exe' : ''));
interface MigrationCase { name: string; set: string | null; previewOnly?: boolean; music?: boolean }
function migrationCases(): MigrationCase[] {
  if (process.env.VPW_MIGRATION_CASES)
    return JSON.parse(readFileSync(process.env.VPW_MIGRATION_CASES, 'utf8'));
  if (!originals) return [];
  const files = readdirSync(originals).filter(file => /\.vpw$/i.test(file)).sort();
  if (!files.length) throw new Error('No migration sources found');
  return files.map(file => {
    const manifest = JSON.parse(execFileSync(tool, ['list', join(originals, file)], { encoding: 'utf8' }));
    return { name: basename(file, file.slice(-4)), set: manifest.rom_set };
  });
}
test.use({ launchOptions: { args: ['--enable-gpu'] } });
test.describe.configure({ mode: 'parallel' });

async function exercise(page: Page, set: string | null, output: string) {
  const loop = () => page.evaluate<Loop>(() => (window as any).call('loopStats'));
  const trace = (seconds: number) => page.evaluate(async seconds => {
    const dump = JSON.parse(await (window as any).call('telemetryDump', [seconds, 'Migration']));
    const moving = dump.samples.balls.flat().filter((b: number[]) => Math.abs(b[4]) > 2);
    const positions = moving.map((b: number[]) => b[1]);
    return {
      time: dump.tableTimeMs,
      travel: moving.length ? Math.max(...positions) - Math.min(...positions) : 0,
      switches: dump.events.filter(e => e.kind === 'switch').length,
      solenoids: dump.events.filter(e => e.kind === 'solenoid').length,
      flippers: new Set(dump.samples.flippers.map(pair => pair.join(','))).size,
    };
  }, seconds);
  const until = (time: number) => expect.poll(async () => (await trace(0)).time,
    { intervals: [150, 250, 500], timeout: 120000 }).toBeGreaterThan(time);
  await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
  await expect(page.getByRole('button', { name: /^Pause / })).toBeVisible({ timeout: 90000 });
  await page.keyboard.press('c');
  await page.keyboard.press('c');
  await until(set ? 9500 : 2000);
  const initial = await loop();
  expect(initial.romRunning, initial.notice).toBe(!!set);
  if (set) expect(initial.romName.toLowerCase()).toBe(set.toLowerCase());
  // On a busy host a wall-clock keypress can start and finish in one machine tick.
  const press = async (key: string, ticks: number) => {
    await page.keyboard.down(key);
    try {
      await until((await trace(0)).time + ticks);
    } finally {
      await page.keyboard.up(key);
    }
  };
  let result = await trace(0);
  for (let attempt = 0; attempt < 3; attempt++) {
    for (let coin = 0; coin < 2; coin++) {
      await press('5', 200);
      await until((await trace(0)).time + 450);
    }
    await press('1', 400);
    const start = (await trace(0)).time;
    await until(start + 3200);
    await press('Space', 1100);
    await until(start + 5400);
    await press('z', 250);
    await press('m', 250);
    await until(start + 6800);
    result = await trace(((await trace(0)).time - start) / 1000);
    if (result.travel > 500) break;
  }
  const final = await loop();
  await page.screenshot({ path: output + '.png', timeout: 90000 });
  const media = await page.evaluate(() => (window as any).decoded);
  writeFileSync(output + '.json', JSON.stringify({ set, initial, final, result, media }, null, 2));
  expect(final.romRunning).toBe(!!set);
  if (set) expect(final.romName.toLowerCase()).toBe(set.toLowerCase());
  expect(final.fps).toBeGreaterThan(0);
  expect(final.handlerCalls).toBeGreaterThan(initial.handlerCalls);
  expect(result.travel, 'Expected ball movement along the playfield').toBeGreaterThan(500);
  expect(media.errors).toBe(0);
  return media;
}

for (const { name, set, previewOnly, music } of migrationCases()) {
  test('Migrated ' + name, async ({ browser, baseURL }) => {
    test.setTimeout(480000);
    if (!bundles || !shots || process.env.VPW_TEST_PREVIEW !== '1') {
      throw new Error('Set VPW_MIGRATION_BUNDLES, VPW_CABINET_SHOTS and VPW_TEST_PREVIEW=1');
    }
    const page = await openContent(browser, baseURL!);
    try {
      const errors: string[] = [];
      page.on('pageerror', error => errors.push(error.message));
      page.on('console', message => {
        if (/exceeds the max buffer|device lost|validation error/i.test(message.text()))
          errors.push(message.text().slice(0, 400));
      });
      await page.addInitScript(observePlayer);
      await addFiles(page, [join(bundles, name + '.vpb')], !!set);
      await page.waitForLoadState('networkidle');
      page.on('requestfailed', request => {
        // Switching tracks cancels the outstanding range of the previous local Blob.
        if (request.resourceType() === 'media' && request.url().startsWith('blob:')
          && request.failure()?.errorText === 'net::ERR_ABORTED') return;
        if (!cancelledPreview(request)) errors.push(request.failure()?.errorText + ' ' + request.url());
      });
      await page.context().setOffline(true);
      await page.reload();
      await clickControl(page.getByRole('button', { name: 'Settings' }));
      await clickControl(page.getByRole('button', { name: 'Content' }));
      await clickControl(page.getByRole('button', { name: 'Library' }));
      await capturePreview(page, shots, name);
      if (!previewOnly) {
        const media = await exercise(page, set, join(shots, name));
        if (music) expect(media.audio, 'Expected local music playback').toBeGreaterThan(0);
      }
      expect(errors).toEqual([]);
    } finally {
      await page.close();
    }
  });
}
