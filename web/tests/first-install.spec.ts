import { clickControl } from './canvas-input';
import { expect, test } from '@playwright/test';
import { readdirSync } from 'node:fs';

test('the standalone VPB worker loads only when requested under the site base', async ({ page }) => {
  const module = readdirSync('dist/assets').find(name => /^bundle-.*\.js$/.test(name));
  expect(module).toBeTruthy();
  const requests: string[] = [];
  page.on('request', request => {
    if (request.url().includes('vpw_bundle_web_bg-')) requests.push(request.url());
  });
  await page.goto('./');
  await page.evaluate(async () => { await navigator.serviceWorker.ready; });
  expect(requests).toHaveLength(0);
  const path = await page.evaluate(async name => {
    const api = await import(new URL('assets/' + name, location.href).href);
    const parts: BlobPart[] = [];
    await api.exportBundle({
      kind: 'export', sources: [{ path: 'small.vpx', blob: new Blob(['fixture']) }],
    }, new WritableStream({ write(chunk) { parts.push(chunk); } }));
    const restored = await api.inspectBundle(new Blob(parts));
    return restored.index.files[0].path;
  }, module);
  expect(path).toBe('small.vpx');
  expect(requests.length).toBeGreaterThan(0);
});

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
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: /^Content/i }));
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

test('the installed player can open Content after an offline reload', async ({ page, context }) => {
  await page.goto('./');
  await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
  await context.setOffline(true);
  await page.reload();
  expect(await page.evaluate(async () => (await fetch('env/bar.hdr')).ok)).toBe(true);
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
  await expect(page.getByRole('button', { name: 'Add files' })).toBeVisible();
});

test('the installed player caches each launcher and tab icon under its base path', async ({ page }) => {
  await page.goto('./');
  await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
  const icons = await page.evaluate(async () => {
    const manifest = document.querySelector<HTMLLinkElement>('link[rel=manifest]')!;
    const { icons } = await (await fetch(manifest.href)).json();
    const links = Array.from(document.querySelectorAll<HTMLLinkElement>('link[rel=icon],link[rel=apple-touch-icon]'));
    const sources: string[] = [...links.map(link => link.href), ...icons.map((icon: { src: string }) => icon.src)];
    return Promise.all(sources.map(async source => {
      const url = new URL(source, manifest.href);
      const cached = await caches.match(url);
      if (!cached) throw new Error(`Missing offline icon: ${url.pathname}`);
      const bitmap = await createImageBitmap(await cached.blob());
      return [url.pathname.split('/').pop(), bitmap.width, bitmap.height];
    }));
  });
  expect(icons).toEqual([
    ['favicon-32.png', 32, 32],
    ['icon-192.png', 192, 192],
    ['apple-touch-icon.png', 180, 180],
    ['icon-192.png', 192, 192],
    ['icon-512.png', 512, 512],
    ['icon-maskable-512.png', 512, 512],
  ]);
});
