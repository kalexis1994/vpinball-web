import { expect, test } from '@playwright/test';

test('first offline install keeps the current screen open', async ({ page }) => {
  // Let the user enter Content before allowing the first worker to claim the tab.
  await page.addInitScript(() => {
    const sw = navigator.serviceWorker;
    const register = sw.register.bind(sw);
    sw.register = async (...args) => {
      await new Promise<void>((resolve) => window.addEventListener('install-now', () => resolve(), { once: true }));
      return register(...args);
    };
  });
  await page.goto('./');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: /^Content/i }).click();
  const heading = page.getByRole('heading', { name: 'Content', exact: true });
  await expect(heading).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event('install-now')));
  await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
  await page.waitForLoadState('networkidle');
  await expect(heading).toBeVisible();
  expect(await page.evaluate(() =>
    (performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming).type
  )).toBe('navigate');
});
