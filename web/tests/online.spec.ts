import { expect, test, type Page } from '@playwright/test';
import { globSync, readFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { clickControl } from './canvas-input';
import { startF14Game } from './f14-game';

test.skip(process.env.VITE_ONLINE !== 'true', 'Requires the local account Worker and simulated email');
test('a server outage leaves the offline library accessible', async ({ page }) => {
  await page.route('**/api/player', route => route.abort());
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: 'Online' }));
  await expect(page.getByRole('heading', { name: 'Server unavailable' })).toBeVisible();
  await clickControl(page.getByRole('button', { name: 'Back to the menu' }));
  await expect(page.getByRole('button', { name: 'Settings' })).toBeVisible();
});

async function signIn(page: Page, viewport = { width: 390, height: 844 }) {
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
  await page.setViewportSize(viewport);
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
  return { nickname, button, click };
}

test('the canvas signs in, claims a nickname, restores a session and signs out', async ({ page }) => {
  const { nickname, button, click } = await signIn(page);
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

test('history, total time and personal bests survive a reload', async ({ page }) => {
  const { click } = await signIn(page);
  await click('Statistics');
  await expect(page.getByText('No games recorded yet')).toBeVisible();
  await page.evaluate(async () => {
    const url = '/api/player/games';
    const { owner } = await (await fetch(url + '?view=owner')).json();
    for (const score of [1500, 2000, 3000, 1500, 15, null]) {
      const response = await fetch(url, {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ owner, score, id: crypto.randomUUID(), title: 'Test table',
          table: 'a'.repeat(64), outcome: score ? 'finished' : 'quit', durationMs: 61000 }),
      });
      if (!response.ok) throw new Error('Failed to save game');
    }
  });
  await page.reload();
  await click('Online');
  await click('Statistics');
  await expect(page.getByRole('heading', { name: /Play time.*0:06:06.*6 entries/ })).toBeVisible();
  await expect(page.getByText(/Test table.*Left early/)).toBeVisible();
  await click('Next');
  await expect(page.getByText('2 / 2')).toBeVisible();
  await click('Personal bests');
  await expect(page.getByText(/Test table.*3,000/)).toBeVisible();
  await expect(page.getByText(/Test table/)).toHaveCount(1);
  await click('Profile');
  await expect(page.getByRole('heading', { name: 'Player profile' })).toBeVisible();
});

test('an F-14 game left from pause adds time without a personal best', async ({ page }) => {
  const table = process.env.VPW_HISTORY_F14;
  test.skip(!table, 'Provide an F-14 bundle with embedded firmware');
  test.setTimeout(200_000);
  const { click } = await signIn(page, { width: 640, height: 480 });
  await click('Back to the menu');
  await click('Settings');
  await click('Content');
  await page.locator('input[type=file]').setInputFiles(table!);
  const review = page.getByRole('dialog');
  await clickControl(review.getByRole('button', { name: /Add all/ }), 60_000);
  await expect(review).toHaveCount(0, { timeout: 45_000 });
  await click('Library');
  await click('Play');
  await expect(page.getByRole('button', { name: /^Pause / })).toBeVisible({ timeout: 60_000 });
  await startF14Game(page);
  await page.keyboard.press('Space', { delay: 1400 });
  await page.keyboard.press('p');
  await click('Quit');
  await click('Online');
  await click('Statistics');
  await expect(page.getByText(/No score.*Left early/)).toBeVisible();
  const summary = await (await page.request.get('/api/player/games')).json();
  expect(summary.entries).toBe(1);
  expect(summary.durationMs).toBeGreaterThan(0);
  expect(summary.rows[0]).toMatchObject({ outcome: 'quit', score: null, durationMs: summary.durationMs });
  await click('Personal bests');
  await expect(page.getByText('No completed scores yet')).toBeVisible();
});
