// Opt-in browser corpus. Inputs are loose VPX, selected ROM ZIP and optional DirectB2S.
import { test, expect, type Browser, type Page } from '@playwright/test';
import { readFileSync, createReadStream, mkdtempSync, rmSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { basename, join, resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';

type Fixture = { name: string; inputs: string[]; set: string | null };
const preview = process.env.VPW_TEST_PREVIEW === '1';
const cases: Fixture[] = process.env.VPW_BUNDLE_CASES
  ? JSON.parse(readFileSync(process.env.VPW_BUNDLE_CASES, 'utf8')) : [];
const tool = resolve('../target/release/vpw-package' + (process.platform === 'win32' ? '.exe' : ''));
test.use({ launchOptions: { args: ['--enable-gpu'] } });
test.describe.configure({ mode: 'parallel' });

async function openContent(browser: Browser, baseURL: string) {
  const page = await browser.newPage({ baseURL, viewport: { width: 960, height: 640 } });
  page.setDefaultTimeout(30000);
  await page.route('**/debug-assets/**', route => route.abort());
  await page.addInitScript(() => Object.defineProperty(window, 'showSaveFilePicker', { value: undefined }));
  page.on('pageerror', error => console.error(error.message));
  await page.goto('./');
  if (preview) await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Content' }).click();
  return page;
}

async function addFiles(page: Page, files: string[], embedded: boolean) {
  await page.locator('input[type=file]').setInputFiles(files);
  const review = page.getByRole('dialog', { name: 'Review import' });
  await expect(review).toBeVisible({ timeout: 120000 });
  await expect(review.getByText('Import error')).toHaveCount(0);
  if (embedded) await expect(review.getByText(/· embedded/)).toBeVisible();
  await review.getByRole('button', { name: /Add all/ }).click();
  await expect(page.getByRole('button', { name: /Export as Bundle/ })).toBeVisible({ timeout: 120000 });
}

async function download(page: Page, directory: string) {
  await page.getByRole('button', { name: /Export as Bundle/ }).click();
  const review = page.getByRole('dialog', { name: 'Export as Bundle' });
  await expect(review.getByRole('button', { name: 'Download' })).toBeVisible();
  const pending = page.waitForEvent('download', { timeout: 150000 });
  await review.getByRole('button', { name: 'Download' }).click();
  const result = await pending;
  const file = join(directory, result.suggestedFilename());
  expect(file).toMatch(/\.vpb$/i);
  await result.saveAs(file);
  await review.getByRole('button', { name: 'Done' }).click();
  execFileSync(tool, ['verify', file]);
  return file;
}

async function hash(file: string) {
  const digest = createHash('sha256');
  for await (const data of createReadStream(file)) digest.update(data);
  return digest.digest('hex');
}

async function play(page: Page, fixture: Fixture) {
  await page.getByRole('button', { name: 'Library' }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  if (preview) {
    // The production build does not expose the development telemetry modules.
    await expect(page.getByRole('button', { name: /^Pause / })).toBeVisible({ timeout: 90000 });
    return;
  }
  const read = () => page.evaluate(async () => {
    const { loopStats } = await import('/src/lib/player.ts');
    const loop = await loopStats();
    if (!loop?.fps) return null;
    return { rom: loop.romRunning ? loop.romName.toLowerCase() : null, fps: loop.fps };
  });
  await expect.poll(async () => (await read())?.rom, { timeout: 90000 }).toBe(fixture.set);
  if (fixture.set !== 'wnbjm_155' || process.env.VPW_FULL_GAME !== '1') return;
  const frame = () => page.evaluate(async () => {
    const host = await (await import('/src/lib/host.ts')).getHost();
    const sim = JSON.parse(await host.call('telemetryDump', [0.25, 'Bundle game'])).tableTimeMs;
    const [credits, ball, score, over] = await Promise.all(
      ['ShownCredits', 'ShownBall', 'ShownScore', 'ShownGameOver'].map(key => host.call('scriptNumber', [key])));
    return { sim, credits, ball, score, over };
  });
  const until = (tick: number) => expect.poll(async () => (await frame()).sim, { timeout: 60000 }).toBeGreaterThan(tick);
  const press = async (key: string, ms: number) => {
    await page.keyboard.down(key);
    await until((await frame()).sim + ms);
    await page.keyboard.up(key);
  };
  await until(10000);
  for (let coin = 0; coin < 4; coin++) {
    await press('5', 140);
    await until((await frame()).sim + 460);
  }
  await expect.poll(async () => (await frame()).credits, { timeout: 15000 }).toBeGreaterThan(0);
  await press('1', 350);
  const balls = new Set<number>();
  let best = 0;
  for (let turn = 0; turn < 115; turn++) {
    const state = await frame();
    if (!state.over && state.ball > 0) {
      if (!balls.has(state.ball)) console.log('Ball', state.ball, state.score);
      balls.add(state.ball);
      best = Math.max(state.score, best);
    }
    if (balls.size >= 3 && state.over === 1) {
      console.log('Game Over', state);
      expect([...balls].slice(0, 3)).toEqual([1, 2, 3]);
      expect(best).toBeGreaterThan(0);
      return;
    }
    await page.keyboard.press('Space', { delay: 850 });
    await page.waitForTimeout(750);
  }
  throw new Error('Game Over was not observed');
}

for (const fixture of cases) {
  test('VPB round trip ' + fixture.name, async ({ browser, baseURL }) => {
    test.setTimeout(540000);
    const dir = mkdtempSync(join(tmpdir(), 'vpw-roundtrip-'));
    const source = await openContent(browser, baseURL!);
    try {
      await addFiles(source, fixture.inputs, false);
      const first = await download(source, dir);
      const index = JSON.parse(execFileSync(tool, ['list', first], { encoding: 'utf8' }));
      expect(index.files.length).toBe(fixture.inputs.length);
      for (const path of fixture.inputs) {
        expect(index.files.find(f => f.path === basename(path))?.sha256).toEqual(await hash(path));
      }
      await source.close();
      const restored = await openContent(browser, baseURL!);
      try {
        const unavailable: string[] = [];
        await addFiles(restored, [first], !!fixture.set);
        if (preview) {
          await restored.waitForLoadState('networkidle');
          restored.on('requestfailed', request => unavailable.push(request.url()));
          await restored.context().setOffline(true);
          await restored.reload();
          await restored.getByRole('button', { name: 'Settings' }).click();
          await restored.getByRole('button', { name: 'Content' }).click();
        } else {
          expect(await restored.evaluate(async () => (await import('/src/lib/library.ts')).listRoms())).toEqual([]);
        }
        const second = await download(restored, mkdtempSync(join(dir, 'copy-')));
        const next = JSON.parse(execFileSync(tool, ['list', second], { encoding: 'utf8' }));
        expect(next).toEqual(index);
        if (process.env.VPW_BUNDLE_PLAY === '1') await play(restored, fixture);
        expect(unavailable).toEqual([]);
      } finally { await restored.close(); }
    } finally {
      if (!source.isClosed()) await source.close();
      rmSync(dir, { recursive: true, force: true });
    }
  });
}
