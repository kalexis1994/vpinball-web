// Opt-in, serial WebGPU measurements with the same import path as the player.
import { test, expect } from '@playwright/test';
import { createReadStream, mkdirSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { basename, resolve } from 'node:path';
import { addFiles, openContent } from './bundle-import';
import type { Loop } from '../src/lib/hostShared';

const tables = process.env.VPW_FRAME_TABLES?.split('|').filter(Boolean) ?? [];
const output = resolve(process.env.VPW_FRAME_OUTPUT ?? '../target/frame-budget/current');
const width = Number(process.env.VPW_FRAME_WIDTH ?? 1280);
const height = Number(process.env.VPW_FRAME_HEIGHT ?? 720);

test.use({ launchOptions: { args: ['--enable-gpu'] } });

for (const table of tables) {
  const name = basename(table, '.vpb');
  test('frame budget ' + name, async ({ browser, baseURL }) => {
    test.setTimeout(240_000);
    const revision = process.env.VPW_FRAME_REVISION ?? execFileSync(
      'git', ['rev-parse', 'HEAD'], { encoding: 'utf8' },
    ).trim();
    mkdirSync(output, { recursive: true });
    const errors: string[] = [];
    const adapter: string[] = [];
    const digest = createHash('sha256');
    for await (const chunk of createReadStream(table)) digest.update(chunk);
    const bundle = digest.digest('hex');
    const page = await openContent(browser, baseURL!);
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => {
      const text = message.text();
      if (/GPU adapter|WebGPU|WebGL|adapter:/.test(text)) adapter.push(text.slice(0, 250));
      if (/device lost|validation error|panicked|out of memory/i.test(text)) errors.push(text.slice(0, 250));
    });
    const call = (op: string, ...args: unknown[]) => page.evaluate(async ({ op, args }) => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      return host.call(op, args);
    }, { op, args });
    const loop = (): Promise<Loop> => call('loopStats');
    const press = (key: string, ms: number) => page.keyboard.press(key, { delay: ms });
    const capture = async (phase: string, attempt: number, exercise: () => Promise<void>) => {
      const before = await loop();
      await call('beginFrameCapture');
      await exercise();
      const trace = JSON.parse(await call('endFrameCapture'));
      const after = await loop();
      const positions = trace.frames.map((f: { movingY: number | null }) => f.movingY).filter(Number.isFinite);
      const travel = positions.length ? Math.max(...positions) - Math.min(...positions) : 0;
      if (phase === 'launch' && (travel < 500 || positions.length < 10)) {
        console.log(name, 'insufficient ball travel on attempt', attempt, travel);
        return false;
      }
      const path = resolve(output, name + '.' + phase);
      writeFileSync(path + '.json', JSON.stringify({
        name, phase, revision, bundle, width, height, attempt, travel,
        browser: browser.version(), adapter, before, after, ...trace,
      }));
      await page.screenshot({ path: path + '.png' });
      expect(trace.overflow).toBe(false);
      expect(trace.frames.length).toBeGreaterThan(10);
      expect(after.romRunning).toBe(true);
      expect(after.romName).toBe(before.romName);
      expect(after.qualityTier).toBe(0);
      expect([after.sceneWidth, after.sceneHeight]).toEqual([width, height]);
      expect([after.sceneWidth, after.sceneHeight]).toEqual([before.sceneWidth, before.sceneHeight]);
      console.log(name, phase, after.romName, after.sceneWidth, after.sceneHeight,
        trace.frames.length, 'frames', after.gpuMs, 'last GPU ms');
      return true;
    };
    try {
      await addFiles(page, [resolve(table)], true);
      await page.evaluate(() => localStorage.setItem('vpw.settings', JSON.stringify({
        adaptive: false, graphics: { adaptive: false, resolution: 100 }, camera: 'perspective',
      })));
      await page.setViewportSize({ width, height });
      await page.reload();
      await page.getByRole('button', { name: 'Play', exact: true }).click();
      await page.getByRole('button', { name: /^Pause / }).waitFor({ timeout: 90000 });
      await call('setPerformanceMonitor', true);
      await page.waitForTimeout(6500);
      expect((await loop()).romRunning).toBe(true);
      await capture('attract', 0, () => page.waitForTimeout(5000));
      let launched = false;
      for (let attempt = 1; !launched && attempt <= 3; attempt++) {
        for (let i = 0; i < 2; i++) {
          await press('5', 200);
          await page.waitForTimeout(500);
        }
        await press('1', 400);
        await page.waitForTimeout(3200);
        launched = await capture('launch', attempt, async () => {
          await press('Space', 1100);
          for (let i = 0; i < 12; i++) {
            await page.waitForTimeout(390);
            await press(i % 2 ? 'm' : 'z', 160);
          }
        });
      }
      expect(launched, 'No active ball crossed 500 table units in the measurement window').toBe(true);
      expect(errors).toEqual([]);
    } finally {
      await page.close();
    }
  });
}
