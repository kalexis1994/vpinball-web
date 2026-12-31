import { clickControl, tapControl } from './canvas-input';
import { expect, test } from '@playwright/test';

test('the launcher credits the original Visual Pinball project without leaving the library', async ({ page, context }) => {
  const upstream = 'https://github.com/vpinball/vpinball';
  await context.route(upstream, route => route.fulfill({ body: 'Upstream project' }));
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'VPINBALL', exact: true })).toBeVisible();
  await expect(page.getByText('Based on', { exact: true })).toBeVisible();
  const link = page.getByRole('link', { name: 'Visual Pinball', exact: true });
  await expect(link).toHaveCSS('pointer-events', 'none');
  await page.keyboard.press('Shift+Tab');
  await expect(link).toBeFocused();
  const popup = page.waitForEvent('popup');
  await page.keyboard.press('Enter');
  const project = await popup;
  await expect(project).toHaveURL(upstream);
  expect(await project.evaluate(() => window.opener)).toBeNull();
  await project.close();
  await expect(page.getByRole('button', { name: 'Settings' })).toBeVisible();
});

test('Space shows a held button and activates it once on release', async ({ page }) => {
  await page.goto('/');
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await expect(settings).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(settings).toBeFocused();
  await page.keyboard.down('Space');
  await expect(settings).toBeVisible();
  await page.keyboard.up('Space');
  await expect(page.getByRole('button', { name: 'Content', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Keys', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test.describe('touch input', () => {
  test.use({ hasTouch: true, viewport: { width: 412, height: 915 } });

  test('the canvas opens settings without the accessibility tree', async ({ page }) => {
    await page.goto('/');
    const settings = page.getByRole('button', { name: 'Settings', exact: true });
    const box = (await settings.boundingBox())!;
    const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    expect(await page.evaluate(({x,y}) => document.elementFromPoint(x,y)?.id, point)).toBe('playfield');
    const mirror = await page.locator('.semantics').elementHandle();
    await mirror!.evaluate(node => node.remove());
    await page.touchscreen.tap(point.x, point.y);
    await expect.poll(() => mirror!.evaluate(node => node.getAttribute('aria-label'))).toMatch(/settings/i);
    await mirror!.evaluate(node => document.querySelector('#root')!.append(node));
    await expect(page.getByRole('button', { name: 'Content' })).toBeVisible();
  });

  test('the engine requests the file picker and text keyboard from the host', async ({ page }) => {
    await page.goto('/');
    const tap = (name: string) => tapControl(page.getByRole('button', { name, exact: true }));
    await tap('Settings');
    await tap('Content');
    const chooser = page.waitForEvent('filechooser');
    await tap('Add files');
    expect((await chooser).isMultiple()).toBe(true);
    await tapControl(page.getByRole('searchbox'));
    await expect(page.getByRole('searchbox')).toBeFocused();
    await page.keyboard.type('abc');
    await expect(page.getByText('No matching files')).toBeVisible();
  });

  test('a cancelled touch restores the keycap without switching tabs', async ({ page }) => {
    await page.goto('/');
    await tapControl(page.getByRole('button', { name: 'Settings', exact: true }));
    const pad = page.getByRole('button', { name: 'Gamepad', exact: true });
    await expect(pad).toHaveAttribute('aria-pressed', 'false');
    // The semantic button appears before the worker's first animation frame.
    // Wait for Rust to present each final state even on software adapters.
    const waitForPaint = () => expect.poll(() => page.evaluate(async () => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      return host.call('interfaceSettled', []);
    }), { timeout: 15000 }).toBe(true);
    await waitForPaint();
    const rect = (await pad.boundingBox())!;
    const contact = { pointerType: 'touch', pointerId: 17, button: 0, bubbles: true,
      clientX: rect.x + rect.width / 2, clientY: rect.y + rect.height / 2 };
    const idle = await pad.screenshot();
    await page.locator('canvas').dispatchEvent('pointerdown', contact);
    await waitForPaint();
    await expect.poll(async () => (await pad.screenshot()).equals(idle)).toBe(false);
    await page.locator('canvas').dispatchEvent('pointercancel', contact);
    await waitForPaint();
    await expect.poll(async () => (await pad.screenshot()).equals(idle)).toBe(true);
    await expect(pad).toHaveAttribute('aria-pressed', 'false');
  });

  test('landscape controls and the mixer fit without tiny touch targets', async ({ page }) => {
    await page.setViewportSize({ width: 740, height: 360 });
    await page.goto('/');
    const button = (name: string) => page.getByRole('button', { name, exact: true });
    await tapControl(button('Settings'));
    await expect(page.getByText('Page 1 of 2', { exact: true })).toBeVisible();
    await tapControl(button('Next page'));
    await expect(button('Restore defaults')).toBeVisible();
    await tapControl(button('Previous page'));
    const flipper = page.getByRole('button', { name: /^Right flipper/ });
    await expect(flipper).toBeVisible();
    expect((await flipper.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await tapControl(flipper);
    await expect(flipper).toHaveText(/PRESS INPUT/);
    await page.keyboard.press('Escape');
    await tapControl(button('Sound'));
    await expect(page.getByRole('slider')).toHaveCount(3);
    await expect(button('Next page')).toHaveCount(0);
  });

  test('About opens each original project separately and returns to Sound', async ({ page, context }) => {
    await context.route('https://github.com/vpinball/*', route => route.fulfill({ body: 'Project' }));
    await page.goto('/');
    await tapControl(page.getByRole('button', { name: 'Settings' }));
    await tapControl(page.getByRole('button', { name: 'Sound' }));
    await tapControl(page.getByRole('button', { name: 'About' }));
    await expect(page.getByText(/An unofficial, open-source Rust port/)).toBeVisible();
    for (const [name, repository] of [['Visual Pinball', 'vpinball'], ['PinMAME', 'pinmame']]) {
      const link = page.getByRole('link', { name, exact: true });
      const popup = page.waitForEvent('popup');
      await tapControl(link);
      const project = await popup;
      await expect(project).toHaveURL('https://github.com/vpinball/' + repository);
      expect(await project.evaluate(() => window.opener)).toBeNull();
      await project.close();
    }
    await tapControl(page.getByRole('button', { name: 'Back to settings' }));
    await expect(page.getByRole('slider', { name: 'Master volume' })).toBeVisible();
  });

  test('only the engine paints touch feedback', async ({ page }) => {
    await page.goto('/');
    const settings = page.getByRole('button', { name: /^Settings/ });
    for (const target of [page.locator('canvas'), settings]) {
      await expect(target).toHaveCSS('-webkit-tap-highlight-color', 'rgba(0, 0, 0, 0)');
    }
    await tapControl(settings);
    const left = page.getByRole('button', { name: /^Left flipper/ });
    await tapControl(left);
    await expect(left).toHaveText(/PRESS INPUT/);
    await page.keyboard.press('Escape');
    await expect(left).toHaveText(/KeyZ/);
  });
});

test('the menu starts on WebGL2 when WebGPU returns a null adapter', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'gpu', {
      value: { requestAdapter: async () => null },
    });
  });
  await page.goto('/?host=main');
  await clickControl(page.getByRole('button', { name: /^Settings/ }));
  await expect(page.getByRole('button', { name: /^Left flipper/ })).toBeVisible();
  expect(await page.locator('canvas').evaluate(canvas =>
    (canvas as HTMLCanvasElement).getContext('webgl2') !== null,
  )).toBe(true);
});

test('menu shortcuts respect key capture and leave settings open', async ({ page }) => {
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: /^Settings/ }));
  const left = page.getByRole('button', { name: /^Left flipper/ });
  await page.keyboard.press('p');
  for (const key of ['f', 'p']) {
    await clickControl(left);
    await expect(left).toHaveText(/PRESS INPUT/);
    await page.keyboard.press(key);
    await expect(left).toContainText('Key' + key.toUpperCase());
  }
  expect(await page.evaluate(() => !!document.fullscreenElement)).toBe(false);
});

test('the engine owns the only visible surface and persists control and mixer changes', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: /^Settings/ }));
  await expect(page.locator('canvas')).toHaveCount(1);
  await expect(page.locator('#root button, #root input[type=range], #root a')).toHaveCount(0);
  await expect(page.locator('.semantics')).toHaveCSS('pointer-events', 'none');
  const left = page.getByRole('button', { name: /^Left flipper/ });
  await clickControl(left);
  await expect(left).toHaveText(/PRESS INPUT/);
  await page.keyboard.press('Escape');
  await expect(left).toHaveText(/KeyZ/);
  await clickControl(left);
  await expect(left).toHaveText(/PRESS INPUT/);
  await page.keyboard.press('a');
  await expect(left).toHaveText(/KeyA/);
  await clickControl(page.getByRole('button', { name: 'Sound' }));
  const volume = page.getByRole('slider', { name: 'Master volume' });
  await volume.focus();
  await page.keyboard.press('Home');
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('vpw.settings')!).volume)).toBe(0);
  await page.reload();
  await clickControl(page.getByRole('button', { name: /^Settings/ }));
  await expect(left).toHaveText(/KeyA/);
  await clickControl(page.getByRole('button', { name: 'Restore defaults' }));
  await expect(left).toHaveText(/KeyZ/);
  await clickControl(page.getByRole('button', { name: 'Sound' }));
  await expect(volume).toHaveAttribute('aria-valuenow', '0');
});

test('the main thread adapter supports keyboard navigation and search', async ({ page }) => {
  await page.goto('/?host=main');
  const content = page.getByRole('button', { name: /^Content/i });
  const settings = page.getByRole('button', {name:'Settings', exact:true});
  await expect(settings).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(settings).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(content).toBeVisible();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(content).toBeFocused();
  await page.keyboard.press('Enter');
  await page.getByRole('searchbox').fill('table');
  await expect(page.getByText('No matching files')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(content).toBeVisible();
});
