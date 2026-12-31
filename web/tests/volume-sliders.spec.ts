import { tapControl } from './canvas-input';
import { expect, test, type Page } from '@playwright/test';

test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

async function mixer(page: Page) {
  await page.goto('/');
  await tapControl(page.getByRole('button', { name: 'Settings' }));
  await tapControl(page.getByRole('button', { name: 'Sound' }));
  const master = page.getByRole('slider', { name: 'Master volume' });
  await expect(master).toBeVisible();
  return master;
}

test('touch follows the painted track and switches to fine control outside the row', async ({ page }) => {
  const master = await mixer(page);
  const { x, y, width, height } = (await master.boundingBox())!;
  const center = y + height / 2;
  expect(height).toBeGreaterThanOrEqual(44);
  await page.touchscreen.tap(x + 18, center);
  await expect(master).toHaveAttribute('aria-valuetext', '0.0%');
  await page.touchscreen.tap(x + width - 18, center);
  await expect(master).toHaveAttribute('aria-valuetext', '100.0%');

  // Exercise native pointer capture with actual touch input on the canvas.
  const session = await page.context().newCDPSession(page);
  const touch = (type: 'touchStart' | 'touchMove', dx: number, dy: number) =>
    session.send('Input.dispatchTouchEvent', {
      type, touchPoints: [{ x: x + width / 2 + dx, y: center + dy }],
    });
  await touch('touchStart', 0, 0);
  await expect(master).toHaveAttribute('aria-valuenow', '0.5');
  await touch('touchMove', 0, 60);
  await touch('touchMove', 32, 60);
  await session.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await expect(master).toHaveAttribute('aria-valuetext', '51.0%');
  await master.press('ArrowRight');
  await expect(master).toHaveAttribute('aria-valuetext', '51.1%');
  await page.reload();
  await tapControl(page.getByRole('button', { name: 'Settings' }));
  await tapControl(page.getByRole('button', { name: 'Sound' }));
  await expect(master).toHaveAttribute('aria-valuenow', '0.511');
});

test('mouse capture clamps the boosted channel and keeps the keyboard in sync', async ({ page }) => {
  await mixer(page);
  const machine = page.getByRole('slider', { name: 'Machine' });
  const { x, y, width, height } = (await machine.boundingBox())!;
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  await expect(machine).toHaveAttribute('aria-valuenow', '0.6');
  await page.mouse.move(x + width + 10, y + height / 2);
  await page.mouse.up();
  await expect(machine).toHaveAttribute('aria-valuetext', '120.0%');
  await page.keyboard.press('ArrowLeft');
  await expect(machine).toHaveAttribute('aria-valuetext', '119.9%');
  await expect(page.getByRole('slider', { name: 'Table' })).toHaveAttribute('aria-valuenow', '1');
});
