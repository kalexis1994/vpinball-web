import { tapControl } from './canvas-input';
import { test, expect } from '@playwright/test';

test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });

test.beforeEach(async ({ page }) => {
  await page.goto('/src/lib/library.ts');
  await page.evaluate(async () => {
    const library = await import('/src/lib/library.ts');
    const rom = { status: 'required', name: 'primus_103', zip: 'primus_103.zip', alternates: [] };
    await library.addTable(new File(['table'], 'Fixture.vpx'), { meta: { rom }, screenshot: null });
    await library.addRom(new File([new Uint8Array([80, 75, 3, 4, 0])], 'primus_104.zip'));
  });
  await page.addInitScript(() => {
    Object.defineProperty(window, 'showSaveFilePicker', {
      value: async ({ suggestedName }) => {
        if (sessionStorage.getItem('dismiss')) {
          sessionStorage.removeItem('dismiss');
          throw new DOMException('Dismissed', 'AbortError');
        }
        const dir = await navigator.storage.getDirectory();
        return dir.getFileHandle(suggestedName, { create: true });
      },
    });
  });
  await page.goto('/');
  await tapControl(page.getByRole('button', { name: 'Settings' }));
  await tapControl(page.getByRole('button', { name: 'Content' }));
  await tapControl(page.getByRole('button', { name: /Export as Bundle.*Fixture/ }));
  await expect(page.getByRole('dialog').getByText('primus_104.zip')).toBeVisible();
});

test('a dismissed picker returns to review and a retry writes the active compatible ROM', async ({ page }) => {
  const save = page.getByRole('button', { name: 'Save Bundle' });
  await page.evaluate(() => sessionStorage.setItem('dismiss', '1'));
  await tapControl(save);
  await expect.poll(() => page.evaluate(() => sessionStorage.getItem('dismiss'))).toBeNull();
  await expect(save).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Done' })).toBeVisible();
  const result = await page.evaluate(async () => {
    const root = await navigator.storage.getDirectory();
    const file = await (await root.getFileHandle('Fixture.vpb')).getFile();
    const { inspectBundle } = await import('/src/lib/bundle/transfer.ts');
    return (await inspectBundle(file)).index.firmware;
  });
  expect(result).toEqual({ status: 'embedded', set: 'primus_104' });
});

test('removing the ROM during review prevents a partial export', async ({ page }) => {
  await page.evaluate(async () => (await import('/src/lib/library.ts')).removeRom('primus_104'));
  await tapControl(page.getByRole('button', { name: 'Save Bundle' }));
  await expect(page.getByText(/Missing firmware/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Save Bundle' })).toHaveCount(0);
  await tapControl(page.getByRole('button', { name: 'Close', exact: true }));
  await expect(page.getByRole('button', { name: /Export as Bundle.*Fixture/ })).toBeVisible();
});
