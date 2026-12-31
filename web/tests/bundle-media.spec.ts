import { clickControl } from './canvas-input';
import { test, expect, type Page } from '@playwright/test';
import { resolve, join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { mkdirSync, rmSync } from 'node:fs';
import { observePlayer, playOffline } from './offline-media-game';
import { cancelledPreview } from './cabinet-captures';

const env = process.env;
const root = resolve('../target/media-check');
const tool = resolve('../target/release/vpw-package' + (process.platform === 'win32' ? '.exe' : ''));
const fixtures = [
  { name: 'nirvana', files: [env.VPW_NIRVANA_ZIP, env.VPW_NIRVANA_PACK], options: 1, media: ['pinup.pupzip','display.dmdpack','companions.bin'] },
  { name: 'tna', files: [env.VPW_TNA_ZIP, env.VPW_TNA_PACK], options: 0, media: ['pinup.pupzip'] },
  { name: 'opm', files: [env.VPW_OPM_ZIP], options: 0, media: ['pinup.pupzip','display.dmdpack','companions.bin'] },
  { name: 'got', files: [env.VPW_GOT_ZIP], options: 0, media: ['display.dmdpack','companions.bin'] },
];

test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });
test.describe.configure({ mode: 'parallel' });

async function content(page: Page) {
  await page.addInitScript(() => Object.defineProperty(window, 'showSaveFilePicker', { value: undefined }));
  await page.goto('./');
  await page.waitForFunction(() => !!navigator.serviceWorker.controller);
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
}

async function add(page: Page, paths: string[], options: number) {
  await page.locator('input[type=file]').setInputFiles(paths);
  const review = page.getByRole('dialog', { name: 'Review import' });
  await expect(review).toBeVisible({ timeout: 240000 });
  console.log((await review.innerText()).slice(0, 480));
  for (let i = 0; i < options; i++) await clickControl(review.getByRole('button', { name: /Next layout/ }));
  if (options) await expect(review.getByRole('button', { name: /Option 2 -/ })).toBeVisible();
  await clickControl(review.getByRole('button', { name: /Add all/ }));
  await expect(page.getByRole('button', { name: /Export as Bundle/ })).toBeVisible({ timeout: 90000 });
}

async function save(page: Page, path: string) {
  await clickControl(page.getByRole('button', { name: /Export as Bundle/ }));
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByRole('button', { name: 'Download' })).toBeVisible({ timeout: 30000 });
  console.log(await dialog.innerText());
  const pending = page.waitForEvent('download', { timeout: 300000 });
  await clickControl(dialog.getByRole('button', { name: 'Download' }));
  const file = await pending;
  await file.saveAs(path);
  await clickControl(dialog.getByRole('button', { name: 'Done' }));
  execFileSync(tool, ['verify', path]);
  return JSON.parse(execFileSync(tool, ['list', path], { encoding: 'utf8' }));
}

if (env.VPW_TEST_PREVIEW && env.VPW_MEDIA_TEST) for (const fixture of fixtures) {
  const { name, files, options, media } = fixture;
  test('multimedia round trip ' + name, async ({ page, browser }) => {
    test.setTimeout(650000);
    mkdirSync(root, { recursive: true });
    const keep = env.VPW_KEEP_EXPORT || env.VPW_REUSE_EXPORT;
    const path = keep ? join(root, name + '.vpb') : test.info().outputPath(name + '.vpb');
    let index;
    if (env.VPW_REUSE_EXPORT) {
      index = JSON.parse(execFileSync(tool, ['list', path], { encoding: 'utf8' }));
    } else {
      await content(page);
      if (files.some(file => !file)) throw new Error('Missing local source ZIP for ' + name);
      await add(page, files.map(file => resolve(file!)), options);
      index = await save(page, path);
    }
    expect(index.files.filter(f => f.role === 'media').map(f => f.path)).toEqual([...media, 'media.json']);
    if (env.VPW_CABINET_SHOTS) expect(index.files.filter(f => f.role === 'profile')).toHaveLength(1);
    await page.context().close();
    const restored = await browser.newPage({ baseURL: test.info().project.use.baseURL, viewport: { width: 1280, height: 720 } });
    const failures = new Set<string>();
    try {
      restored.on('pageerror', e => failures.add(e.message));
      restored.on('console', m => {
        if (m.type() === 'error' || /panicked|script failed|VBScript error|device lost|validation error|(FlexDMD|PinUp|Table music) .*unavailable/i.test(m.text())) {
          console.error(name, m.text().slice(0, 200));
          failures.add(m.text().slice(0, 200));
        }
      });
      await restored.addInitScript(observePlayer);
      await content(restored);
      await add(restored, [path], 0);
      await restored.waitForLoadState('networkidle');
      restored.on('requestfailed', r => {
        if (cancelledPreview(r)) return;
        // Replacing a video cancels outstanding byte ranges of its local Blob.
        const reason = r.failure()?.errorText;
        if (r.url().startsWith('blob:') && reason === 'net::ERR_ABORTED') return;
        failures.add(reason + ' ' + r.url());
      });
      await restored.context().setOffline(true);
      await restored.reload();
      await clickControl(restored.getByRole('button', { name: 'Settings' }));
      await clickControl(restored.getByRole('button', { name: 'Content' }));
      await expect(restored.getByRole('button', { name: /^Remove / })).toHaveCount(1);
      await playOffline(restored, name, join(root, name + '-game'));
      expect([...failures]).toEqual([]);
    } finally {
      await restored.close();
      if (!keep) rmSync(path, { force: true });
    }
  });
}
