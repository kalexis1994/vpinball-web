import { clickControl } from './canvas-input';
import { readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });

test('a saved cabinet camera starts in perspective and cycles through all three views', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('vpw.settings', JSON.stringify({ camera: 'cabinet' })));
  await page.goto('/');
  await clickControl(button(page, 'Settings'));
  await clickControl(button(page, 'View'));
  await clickControl(button(page, 'Camera PERSPECTIVE'));
  await clickControl(button(page, 'Camera OVERHEAD'));
  await expect(button(page, 'Camera FRONT')).toBeVisible();
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('vpw.settings')!).camera)).toBe('front');
});

test('graphics presets and individual overrides survive a reload', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const open = async () => {
    await clickControl(page.getByRole('button', { name: /^Settings/ }));
    await clickControl(button(page, 'Graphics'));
  };
  await open();
  await expect(button(page, 'High')).toHaveAttribute('aria-pressed', 'true');
  await clickControl(button(page, 'Low'));
  await expect(button(page, 'Render resolution 70%')).toBeVisible();
  await expect(button(page, 'Dynamic shadows')).toHaveAttribute('aria-pressed', 'false');
  await clickControl(button(page, 'Medium'));
  await expect(button(page, 'Dynamic shadows')).toHaveAttribute('aria-pressed', 'true');
  await expect(button(page, 'Playfield reflections')).toHaveAttribute('aria-pressed', 'false');
  await clickControl(button(page, 'Playfield reflections'));
  // WebGL2 with multisampling has no readable depth texture.
  const occlusion = page.getByRole('button', { name: /^Ambient occlusion/ });
  const canSampleDepth = await occlusion.isEnabled();
  if (canSampleDepth) {
    await expect(occlusion).toHaveAttribute('aria-pressed', 'false');
    await clickControl(occlusion);
  } else {
    await expect(occlusion).toHaveAccessibleName('Ambient occlusion unavailable');
  }
  await clickControl(button(page, 'HDR exposure 100%'));
  await expect(button(page, 'HDR exposure 125%')).toBeVisible();
  await clickControl(button(page, 'Tone mapping Table'));
  // A previous override already deselected Medium. Wait for the worker to
  // apply the last change before reloading the page and checking persistence.
  await expect(button(page, 'Tone mapping Reinhard')).toBeVisible();
  await expect(button(page, 'Medium')).toHaveAttribute('aria-pressed', 'false');
  await page.reload();
  await open();
  await expect(button(page, 'Playfield reflections')).toHaveAttribute('aria-pressed', 'true');
  if (canSampleDepth) await expect(occlusion).toHaveAttribute('aria-pressed', 'true');
  await expect(button(page, 'Tone mapping Reinhard')).toBeVisible();
  await expect(button(page, 'HDR exposure 125%')).toBeVisible();
  await clickControl(button(page, 'Flat renderer'));
  await clickControl(button(page, 'High'));
  await expect(button(page, 'Flat renderer')).toHaveAttribute('aria-pressed', 'false');
  await expect(button(page, 'Tone mapping Table')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(button(page, 'Graphics')).toBeVisible();
});

const library = process.env.VPW_VISUAL_TABLES;
const table = library && readdirSync(library).find(name => /^F-14 .*PHPR.*\.vpb$/i.test(name));

test('live graphics settings resize the scene and keep the F-14 ROM running', async ({ page }) => {
  test.skip(!table, 'Requires the local F-14 PHPR package.');
  test.setTimeout(240_000);
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => {
    if (/exceeds the max buffer|device lost|validation error/i.test(message.text()) && errors.length < 10)
      errors.push(message.text().slice(0, 400));
  });
  await page.setViewportSize({ width: 480, height: 850 });
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: /^Settings/ }));
  await clickControl(button(page, 'Graphics'));
  await clickControl(button(page, 'Low'));
  await clickControl(button(page, 'Back to settings'));
  await clickControl(button(page, 'View'));
  await clickControl(button(page, 'Camera PERSPECTIVE'));
  await expect(button(page, 'Camera OVERHEAD')).toBeVisible();
  await clickControl(page.getByRole('button', { name: /^Content/i }));
  await page.locator('input[type=file]').setInputFiles(resolve(library!, table!));
  const review = page.getByRole('dialog');
  await clickControl(review.getByRole('button', { name: /Add all/ }), 60_000);
  await expect(review).toHaveCount(0, { timeout: 30_000 });
  await clickControl(button(page, 'Library'));
  await clickControl(button(page, 'Play'));
  const pause = page.getByRole('button', { name: /^Pause/i });
  await pause.waitFor({ timeout: 150_000 });
  const stats = () => page.evaluate(async () => (await import('/src/lib/player.ts')).loopStats());
  const bakeStep = () => page.evaluate(async () => {
    const { onBake } = await import('/src/lib/player.ts');
    let current = '';
    const unsubscribe = onBake((step: string) => { current = step; });
    unsubscribe();
    return current;
  });
  expect(await bakeStep()).toBe('idle');
  const camera = () => page.evaluate(async () => (await import('/src/lib/player.ts')).cameraView());
  await expect.poll(camera).toBe('overhead');
  const fullscreen = () => page.evaluate(() => document.fullscreenElement === document.documentElement);
  await page.keyboard.press('f');
  await expect.poll(fullscreen).toBe(true);
  await expect(pause).toBeVisible();
  await page.keyboard.down('p');
  await expect(button(page, 'Exit full screen')).toBeVisible();
  await page.keyboard.down('p'); // Holding P must not immediately resume play.
  await page.keyboard.up('p');
  await page.keyboard.press('f');
  await expect(button(page, 'Full screen')).toBeVisible();
  await expect.poll(fullscreen).toBe(false);
  await page.keyboard.press('p');
  await expect(pause).toBeVisible();
  await clickControl(pause);
  await clickControl(button(page, 'Full screen'));
  await expect(button(page, 'Exit full screen')).toBeVisible();
  expect(await page.evaluate(() => document.fullscreenElement === document.documentElement)).toBe(true);
  await clickControl(button(page, 'Exit full screen'));
  await expect(button(page, 'Full screen')).toBeVisible();
  await clickControl(button(page, 'Graphics'));
  await clickControl(button(page, 'Flat renderer'));
  await clickControl(button(page, 'Back to pause'));
  await clickControl(button(page, 'Camera OVERHEAD'));
  await expect(button(page, 'Camera FRONT')).toBeVisible();
  await expect.poll(camera).toBe('front');
  await clickControl(button(page, 'Resume'));
  await pause.waitFor();
  await page.keyboard.press('c');
  await expect.poll(camera).toBe('perspective');
  await page.keyboard.press('c');
  await expect.poll(camera).toBe('overhead');
  await page.keyboard.press('c');
  await expect.poll(camera).toBe('front');
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('vpw.settings')!).camera)).toBe('front');
  for (const [preset, scale] of [['Low', 0.7], ['Medium', 0.85], ['High', 1]] as const) {
    await clickControl(pause);
    await clickControl(button(page, 'Graphics'));
    await clickControl(button(page, preset));
    await clickControl(button(page, 'Adaptive resolution'));
    await clickControl(button(page, 'Back to pause'));
    await clickControl(button(page, 'Resume'));
    await expect.poll(async () => (await stats())?.sceneWidth).toBe(Math.round(480 * scale));
    await expect.poll(async () => (await stats())?.romRunning).toBe(true);
    expect((await stats())?.romName).toBe('f14_l1');
    if (preset === 'Low') expect(await bakeStep()).toBe('idle');
    else await expect.poll(bakeStep).not.toBe('idle');
  }
  expect(errors).toEqual([]);
});
