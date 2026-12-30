import { expect, test } from '@playwright/test';

test('the launcher credits the original Visual Pinball project without leaving the library', async ({ page, context }) => {
  const upstream = 'https://github.com/vpinball/vpinball';
  await context.route(upstream, route => route.fulfill({ body: 'Upstream project' }));
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'VPINBALL', exact: true })).toBeVisible();
  await expect(page.getByText('Based on', { exact: true })).toBeVisible();
  const link = page.getByRole('link', { name: 'Visual Pinball', exact: true });
  await expect(link).toHaveAttribute('href', upstream);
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

  test('a cancelled touch restores the keycap without switching tabs', async ({ page }) => {
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings', exact: true }).tap();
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
    await pad.dispatchEvent('pointerdown', contact);
    await waitForPaint();
    await expect.poll(async () => (await pad.screenshot()).equals(idle)).toBe(false);
    await pad.dispatchEvent('pointercancel', contact);
    await waitForPaint();
    await expect.poll(async () => (await pad.screenshot()).equals(idle)).toBe(true);
    await expect(pad).toHaveAttribute('aria-pressed', 'false');
  });

  test('landscape controls and the mixer fit without tiny touch targets', async ({ page }) => {
    await page.setViewportSize({ width: 740, height: 360 });
    await page.goto('/');
    const button = (name: string) => page.getByRole('button', { name, exact: true });
    await button('Settings').tap();
    await expect(page.getByText('Page 1 of 2', { exact: true })).toBeVisible();
    await button('Next page').tap();
    await expect(button('Restore defaults')).toBeVisible();
    await button('Previous page').tap();
    const flipper = page.getByRole('button', { name: /^Right flipper/ });
    await expect(flipper).toBeVisible();
    expect((await flipper.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await flipper.tap();
    await expect(flipper).toHaveText(/PRESS INPUT/);
    await page.keyboard.press('Escape');
    await button('Sound').tap();
    await expect(page.getByRole('slider')).toHaveCount(3);
    await expect(button('Next page')).toHaveCount(0);
  });

  test('About opens each original project separately and returns to Sound', async ({ page, context }) => {
    await context.route('https://github.com/vpinball/*', route => route.fulfill({ body: 'Project' }));
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).tap();
    await page.getByRole('button', { name: 'Sound' }).tap();
    await page.getByRole('button', { name: 'About' }).tap();
    await expect(page.getByText(/An unofficial, open-source Rust port/)).toBeVisible();
    for (const [name, repository] of [['Visual Pinball', 'vpinball'], ['PinMAME', 'pinmame']]) {
      const link = page.getByRole('link', { name, exact: true });
      const popup = page.waitForEvent('popup');
      await link.tap();
      const project = await popup;
      await expect(project).toHaveURL('https://github.com/vpinball/' + repository);
      expect(await project.evaluate(() => window.opener)).toBeNull();
      await project.close();
    }
    await page.getByRole('button', { name: 'Back to settings' }).tap();
    await expect(page.getByRole('slider', { name: 'Master volume' })).toBeVisible();
  });

  test('only the engine paints touch feedback', async ({ page }) => {
    await page.goto('/');
    const settings = page.getByRole('button', { name: /^Settings/ });
    for (const target of [page.locator('canvas'), settings]) {
      await expect(target).toHaveCSS('-webkit-tap-highlight-color', 'rgba(0, 0, 0, 0)');
    }
    await settings.tap();
    const left = page.getByRole('button', { name: /^Left flipper/ });
    await left.tap();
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
  await page.getByRole('button', { name: /^Settings/ }).click();
  await expect(page.getByRole('button', { name: /^Left flipper/ })).toBeVisible();
  expect(await page.locator('canvas').evaluate(canvas =>
    (canvas as HTMLCanvasElement).getContext('webgl2') !== null,
  )).toBe(true);
});

test('menu shortcuts respect key capture and leave settings open', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: /^Settings/ }).click();
  const left = page.getByRole('button', { name: /^Left flipper/ });
  await page.keyboard.press('p');
  for (const key of ['f', 'p']) {
    await left.click();
    await expect(left).toHaveText(/PRESS INPUT/);
    await page.keyboard.press(key);
    await expect(left).toContainText('Key' + key.toUpperCase());
  }
  expect(await page.evaluate(() => !!document.fullscreenElement)).toBe(false);
});

test('the engine owns the only visible surface and persists control and mixer changes', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await page.getByRole('button', { name: /^Settings/ }).click();
  await expect(page.locator('canvas')).toHaveCount(1);
  await expect(page.locator('.semantics > button').first()).toHaveCSS('opacity', '0');
  const left = page.getByRole('button', { name: /^Left flipper/ });
  await left.click();
  await expect(left).toHaveText(/PRESS INPUT/);
  await page.keyboard.press('Escape');
  await expect(left).toHaveText(/KeyZ/);
  await left.click();
  await expect(left).toHaveText(/PRESS INPUT/);
  await page.keyboard.press('a');
  await expect(left).toHaveText(/KeyA/);
  await page.getByRole('button', { name: 'Sound' }).click();
  const volume = page.getByRole('slider', { name: 'Master volume' });
  await volume.focus();
  await page.keyboard.press('Home');
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('vpw.settings')!).volume)).toBe(0);
  await page.reload();
  await page.getByRole('button', { name: /^Settings/ }).click();
  await expect(left).toHaveText(/KeyA/);
  await page.getByRole('button', { name: 'Restore defaults' }).click();
  await expect(left).toHaveText(/KeyZ/);
  await page.getByRole('button', { name: 'Sound' }).click();
  await expect(volume).toHaveValue('0');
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
