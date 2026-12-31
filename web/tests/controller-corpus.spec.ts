import { clickControl } from './canvas-input';
// VPW_CONTROLLER_CASES points at a local JSON array. Keep tables and firmware out of git.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, resolve } from 'node:path';
import { expect, test } from '@playwright/test';

interface Cabinet {
  table: string;
  firmware?: string;
  set: string | null;
  backglass?: string;
  leds?: number;
}

const path = process.env.VPW_CONTROLLER_CASES;
const cabinets: Cabinet[] = path ? JSON.parse(readFileSync(path, 'utf8').replace(/^\uFEFF/, '')) : [];
const output = resolve('../target/controller-audit', process.env.VPW_BROWSER_RUN ?? 'latest');
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });
test.describe.configure({ mode: 'parallel' });

for (const [index, cabinet] of cabinets.entries()) {
  const id = String(index + 1).padStart(2, '0');
  test(`controller ${id} ${basename(cabinet.table)}`, async ({ page }) => {
    test.setTimeout(240_000);
    mkdirSync(output, { recursive: true });
    const errors: string[] = [];
    let panel = '';
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => {
      const text = message.text();
      if (text.includes('DirectB2S loaded')) panel = text;
      if (/panicked|device lost|out of memory|validation error|VBScript error|Init failed|invalid DirectB2S/i.test(text)
          && errors.length < 10) errors.push(text.slice(0, 300));
    });
    await page.goto('/');
    await clickControl(page.getByRole('button', { name: 'Settings' }));
    await clickControl(page.getByRole('button', { name: 'Content' }));
    const inputs = [cabinet.table, cabinet.firmware, cabinet.backglass].filter((f): f is string => !!f);
    await page.locator('input[type=file]').setInputFiles(inputs);
    const dialog = page.getByRole('dialog');
    await clickControl(dialog.getByRole('button', { name: /Add all/ }), 90_000);
    await expect(dialog).toHaveCount(0, { timeout: 45_000 });
    await clickControl(page.getByRole('button', { name: 'Library' }));
    await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
    const read = () => page.evaluate(async () => {
      const player = await import('/src/lib/player.ts');
      const loop = await player.loopStats();
      if (!loop?.fps) return null;
      const host = await (await import('/src/lib/host.ts')).getHost();
      const { tableTimeMs } = JSON.parse(await host.call<string>('telemetryDump', [0.25, 'controller']));
      const enabled = await host.call<number>('scriptNumber', ['B2SOn']);
      const { romName, romRunning, boardMsTotal, handlerCalls, balls, fps, soundRate } = loop;
      return { tableTimeMs, enabled, romName, romRunning, boardMsTotal, handlerCalls, balls, fps, soundRate };
    });
    await expect.poll(read, { timeout: 110_000 }).toBeTruthy();
    await page.evaluate(async () => {
      const player = await import('/src/lib/player.ts');
      await player.setCameraView('perspective');
      await player.setTelemetry(true);
    });
    const waitUntil = async (deadline: number) => {
      await expect.poll(async () => (await read())?.tableTimeMs ?? -1,
        { timeout: 60_000, intervals: [250, 500, 1000] }).toBeGreaterThanOrEqual(deadline);
    };
    const first = (await read())!;
    await waitUntil(cabinet.set ? 10000 : 1500);
    const press = async (key: string, duration: number) => {
      await page.keyboard.down(key);
      await waitUntil((await read())!.tableTimeMs + duration);
      await page.keyboard.up(key);
    };
    await press('5', 180);
    await press('5', 180);
    await waitUntil((await read())!.tableTimeMs + 1000);
    await press('1', 200);
    await waitUntil((await read())!.tableTimeMs + 2400);
    await press('Space', 800);
    await press('z', 140);
    await press('m', 140);
    await waitUntil((await read())!.tableTimeMs + 1500);
    const last = (await read())!;
    await page.screenshot({ path: resolve(output, id + '.png') });
    const report = { table: basename(cabinet.table), expected: cabinet.set, first, last, panel, errors };
    writeFileSync(resolve(output, id + '.json'), JSON.stringify(report, null, 2));
    expect(errors).toEqual([]);
    expect(last.romRunning).toBe(Boolean(cabinet.set));
    expect(last.handlerCalls).toBeGreaterThan(first.handlerCalls);
    if (cabinet.set) {
      expect(last.romName.toLowerCase()).toBe(cabinet.set.toLowerCase());
      expect(last.boardMsTotal).toBeGreaterThan(first.boardMsTotal);
    }
    if (cabinet.leds !== undefined) {
      expect(panel).toContain(`${cabinet.leds} LED displays`);
      expect(Math.abs(last.enabled)).toBe(1);
    }
  });
}
