import { expect, test } from '@playwright/test';
import { globSync, readFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { clickControl } from './canvas-input';

test.skip(process.env.VITE_ONLINE !== 'true', 'Requires the local account Worker and simulated email');
test('a server outage leaves the offline library accessible', async ({ page }) => {
  await page.route('**/api/player', route => route.abort());
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: 'Online' }));
  await expect(page.getByRole('heading', { name: 'Server unavailable' })).toBeVisible();
  await clickControl(page.getByRole('button', { name: 'Back to the menu' }));
  await expect(page.getByRole('button', { name: 'Settings' })).toBeVisible();
});

test('the canvas signs in, claims a nickname, restores a session and signs out', async ({ page }) => {
  const email = randomUUID() + '@example.com';
  const nickname = 'Tilt_' + randomUUID().slice(0, 8);
  const messages = () => globSync('../online/.wrangler/tmp/email/*/email-text/*.txt');
  const existing = new Set(messages());
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  const click = (name: string) => clickControl(button(name));
  const fill = async (label: string, value: string) => {
    const input = page.getByLabel(label, { exact: true });
    await clickControl(input);
    await expect(input).toBeFocused();
    await page.keyboard.insertText(value);
  };
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await click('Online');
  await fill('Email address', email);
  await click('Send code');
  await expect(page.getByLabel('8-digit code')).toBeVisible();
  let otp = '';
  await expect.poll(() => {
    const file = messages().find(path => !existing.has(path));
    otp = file ? readFileSync(file, 'utf8').match(/\b\d{8}\b/)?.[0] ?? '' : '';
    return otp.length;
  }).toBe(8);
  await fill('8-digit code', otp);
  await page.keyboard.press('Enter');
  await fill('Nickname', nickname);
  await click('Save public nickname');
  await expect(page.getByText(nickname, { exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Player profile' })).toBeVisible();
  await expect(button('Lightning badge')).toHaveAttribute('aria-pressed', 'true');
  await click('Robot badge');
  await expect(button('Robot badge')).toHaveAttribute('aria-pressed', 'true');
  await page.reload();
  await click('Online');
  await expect(page.getByText(nickname, { exact: true })).toBeVisible();
  await expect(button('Robot badge')).toHaveAttribute('aria-pressed', 'true');
  await click('Sign out');
  await expect(page.getByLabel('Email address')).toBeVisible();
  await click('Back to the menu');
  await click('Settings');
  await expect(button('About')).toBeVisible();
});
