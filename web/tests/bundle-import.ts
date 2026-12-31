import { clickControl } from './canvas-input';
import { expect, type Browser, type Page } from '@playwright/test';

const preview = process.env.VPW_TEST_PREVIEW === '1';

export async function openContent(browser: Browser, baseURL: string) {
  const page = await browser.newPage({ baseURL, viewport: { width: 960, height: 640 } });
  page.setDefaultTimeout(30000);
  await page.route('**/debug-assets/**', route => route.abort());
  await page.addInitScript(() => Object.defineProperty(window, 'showSaveFilePicker', { value: undefined }));
  page.on('pageerror', error => console.error(error.message));
  await page.goto('./');
  if (preview) await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
  return page;
}

export async function addFiles(page: Page, files: string[], embedded: boolean) {
  await page.locator('input[type=file]').setInputFiles(files);
  const review = page.getByRole('dialog', { name: 'Review import' });
  await expect(review).toBeVisible({ timeout: 120000 });
  await expect(review.getByText('Import error')).toHaveCount(0);
  if (embedded) await expect(review.getByText(/· embedded/)).toBeVisible();
  await clickControl(review.getByRole('button', { name: /Add all/ }));
  await expect(review).toBeHidden({ timeout: 120000 });
  await expect(page.getByRole('button', { name: /Export as Bundle/ }).first()).toBeVisible({ timeout: 120000 });
}
