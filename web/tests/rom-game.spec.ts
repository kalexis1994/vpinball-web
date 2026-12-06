import { basename, resolve } from 'node:path';
import { expect, test } from '@playwright/test';

test('import a real table and its ROM, start the machine and play', async ({ page }) => {
  const table = process.env.VPW_TABLE;
  const rom = process.env.VPW_ROM;
  test.skip(!table && !rom, 'Set VPW_TABLE and VPW_ROM to a matching pair.');
  if (!table || !rom) throw new Error('Provide both VPW_TABLE and VPW_ROM.');
  test.setTimeout(180_000);
  const set = basename(rom).replace(/\.zip$/i, '').toLowerCase();
  await page.goto('/');
  await page.getByRole('button', { name: /^Content/i }).click();
  await page.locator('input[type=file]').setInputFiles([resolve(table), resolve(rom)]);
  const review = page.getByRole('dialog');
  await expect(review.getByText(/· available/)).toBeVisible({ timeout: 45_000 });
  await review.getByRole('button', { name: /Add all/ }).click();
  await expect(review).toHaveCount(0, { timeout: 30_000 });
  await page.getByRole('button', { name: 'Back to the menu' }).click();
  await page.getByRole('button', { name: /^Play/i }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const read = () => page.evaluate(async () => {
    const { loopStats } = await import('/src/lib/player.ts');
    return loopStats();
  });
  await expect.poll(async () => {
    const loop = await read();
    return loop?.romRunning && loop.romName.toLowerCase() === set && loop.fps > 0;
  }, { timeout: 90_000 }).toBe(true);
  const before = (await read()).handlerCalls;
  for (const key of ['5', '1', 'Space', 'z', 'm']) {
    await page.keyboard.down(key);
    await page.waitForTimeout(key === 'Space' ? 600 : 100);
    await page.keyboard.up(key);
  }
  await expect.poll(async () => (await read()).handlerCalls).toBeGreaterThan(before);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: /resume/i })).toBeVisible();
});
