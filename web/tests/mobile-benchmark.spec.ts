import { tapControl } from './canvas-input';
// Exercise the on-device workflow, including adapters without timestamps.
import { expect, test } from '@playwright/test';
import { resolve } from 'node:path';
import { addFiles } from './bundle-import';

const table = process.env.VPW_MOBILE_BENCHMARK;
test.use({
  viewport: { width: 412, height: 915 }, hasTouch: true, deviceScaleFactor: 2,
  launchOptions: { args: ['--enable-gpu'] },
});

for (const fallback of [false, true]) {
  test('touch benchmark ' + (fallback ? 'without timestamps' : 'with timestamps'), async ({ page }, info) => {
    test.skip(!table, 'Set VPW_MOBILE_BENCHMARK to a bundle with firmware.');
    test.setTimeout(180000);
    const errors: string[] = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => {
      if (/graphics device rejected|device lost|validation error|panicked/i.test(message.text())) {
        errors.push(message.text().slice(0, 250));
      }
    });
    if (fallback) {
      // Exercise the real device retry, retaining WebGPU and the worker.
      await page.route('**/game.worker.ts*', async route => {
        const response = await route.fetch();
        const body = `
          const createDevice = GPUAdapter.prototype.requestDevice;
          GPUAdapter.prototype.requestDevice = function(options) {
            if (options?.requiredFeatures?.includes('timestamp-query')) {
              return Promise.reject(new Error('Simulated timestamp rejection'));
            }
            return createDevice.call(this, options);
          };
        ` + await response.text();
        await route.fulfill({ response, body });
      });
    }
    const call = (op: string) => page.evaluate(async op =>
      (await (await import('/src/lib/host.ts')).getHost()).call(op, []), op);
    const status = async () => JSON.parse(await call('shaderBenchmarkStatus'));
    const pause = page.getByRole('button', { name: /^Pause / });
    const benchmark = page.getByRole('button', { name: 'GPU benchmark' });
    const resume = page.getByRole('button', { name: 'Resume' });
    await page.goto('/');
    await tapControl(page.getByRole('button', { name: 'Settings' }));
    await tapControl(page.getByRole('button', { name: 'Content' }));
    await addFiles(page, [resolve(table!)], true);
    await page.evaluate(() => localStorage.setItem('vpw.settings', JSON.stringify({
      graphics: { adaptive: false, resolution: 100 }, camera: 'perspective',
    })));
    await page.reload();
    await tapControl(page.getByRole('button', { name: 'Play', exact: true }));
    await pause.waitFor({ timeout: 90000 });
    await page.waitForTimeout(6500);
    const before = await call('loopStats');
    expect(before.romRunning).toBe(true);
    await tapControl(pause);
    await tapControl(benchmark);
    await expect.poll(async () => (await status())?.state, { timeout: 30000 }).toMatch(/^(done|error)$/);
    await page.screenshot({ path: info.outputPath('portrait.png') });
    expect(await status()).toMatchObject({
      state: 'done', source: fallback ? 'Submit + wait' : 'GPU', visuallyEquivalent: true,
      width: before.sceneWidth, height: before.sceneHeight,
    });
    await tapControl(benchmark);
    await tapControl(resume);
    await pause.waitFor();
    await expect.poll(async () => (await status()).state).toBe('error');
    await page.waitForTimeout(700);
    expect(await call('loopStats')).toMatchObject({ romRunning: true, romName: before.romName });
    expect(errors).toEqual([]);
  });
}
