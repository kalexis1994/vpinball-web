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
  await click('Competitive profile');
  await expect(page.getByText('No completed scores yet')).toBeVisible();
  await click('Profile');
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
  await click('Competitive profile');
  await clickControl(page.getByRole('button', { name: /Test table.*Unranked.*3,000/ }));
  await expect(page.getByText(/3,000.*\+1,000.*New best/)).toBeVisible();
  await expect(page.getByText(/15\s+-1,485/)).toBeVisible();
  await expect(page.getByText(/New best/)).toHaveCount(3);
  await page.waitForTimeout(550);
  await page.screenshot({ path: test.info().outputPath('personal-history.png') });
  // Add enough tables and scores to exercise the two independent pagers.
  await page.evaluate(async () => {
    const url = '/api/player/games';
    const { owner } = await (await fetch(url + '?view=owner')).json();
    for (const key of ['b', 'c', 'd', 'e', 'a']) {
      const response = await fetch(url, {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ owner, score: 4000, id: crypto.randomUUID(),
          title: key === 'a' ? 'Test table' : 'Arcade ' + key,
          table: key.repeat(64), outcome: 'finished', durationMs: 61000 }),
      });
      if (!response.ok) throw new Error('Failed to save game');
    }
  });
  await click('Tables');
  await click('Next');
  await clickControl(page.getByRole('button', { name: /Test table.*4,000/ }));
  await expect(page.getByText(/4,000.*\+3,985.*New best/)).toBeVisible();
  await click('Older');
  await expect(page.getByText(/1,500.*First/)).toBeVisible();
  await click('Newer');
  await expect(page.getByText(/4,000.*\+3,985.*New best/)).toBeVisible();
  await click('Tables');
  await expect(page.getByText('2 / 2')).toBeVisible();
  await click('Prev');
  await expect(page.getByRole('button', { name: /Arcade .*Score history/ })).toHaveCount(4);
  await click('Profile');
  await click('Sign out');
  await expect(page.getByLabel('Email address')).toBeVisible();
  await expect(page.getByText(/Test table/)).toHaveCount(0);
});

async function launchF14(page: Page, ranked: boolean) {
  const table = process.env.VPW_HISTORY_F14;
  test.skip(!table, 'Provide an F-14 bundle with embedded firmware');
  const controls = await signIn(page, { width: 640, height: 480 });
  const { click } = controls;
  let edition = '';
  await click('Back to the menu');
  await click('Settings');
  await click('Content');
  await page.locator('input[type=file]').setInputFiles(table!);
  const review = page.getByRole('dialog');
  await clickControl(review.getByRole('button', { name: /Add all/ }), 60_000);
  await expect(review).toHaveCount(0, { timeout: 45_000 });
  await click('Library');
  if (ranked) {
    const card = page.getByRole('button', { name: /F-14.*Personal best --.*World rank Unranked/ });
    await clickControl(card, 15_000);
    await expect(page.getByRole('heading', { name: /F-14 Tomcat/ })).toBeVisible();
    const refreshed = page.waitForResponse(r => r.url().includes('/api/rankings?table='));
    await click('Refresh');
    expect((await refreshed).ok()).toBe(true);
    await expect(page.getByText(/Public nickname and score/)).toBeVisible();
    const ticket = page.waitForResponse(r => r.url().endsWith('/api/rankings') && r.request().method() === 'POST');
    await click('Play ranked');
    const start = await ticket;
    expect(start.ok()).toBe(true);
    edition = start.request().postDataJSON().table;
  } else {
    await click('Play');
  }
  await expect(page.getByRole('button', { name: /^Pause / })).toBeVisible({ timeout: 60_000 });
  const read = await startF14Game(page);
  return { ...controls, read, edition };
}

test('an F-14 game left from pause adds time without a personal best', async ({ page }) => {
  test.setTimeout(200_000);
  const { click } = await launchF14(page, !!process.env.VPW_RANKED_TEST);
  await page.keyboard.press('Space', { delay: 1400 });
  await page.keyboard.press('p');
  await click('Quit');
  await click('Online');
  if (process.env.VPW_RANKED_TEST) {
    await click('Rankings');
    await expect(page.getByText('Only verified scores are ranked')).toBeVisible();
    await click('Profile');
  }
  await click('Statistics');
  await expect(page.getByText(/No score.*Left early/)).toBeVisible();
  const summary = await (await page.request.get('/api/player/games')).json();
  expect(summary.entries).toBe(1);
  expect(summary.durationMs).toBeGreaterThan(0);
  expect(summary.rows[0]).toMatchObject({ outcome: 'quit', score: null, durationMs: summary.durationMs });
  await click('Personal bests');
  await expect(page.getByText('No completed scores yet')).toBeVisible();
});

test('a complete browser game is replayed before it appears in Rankings', async ({ page }) => {
  await finishRankedGame(page, 'verified');
});

test('continuous launcher automation is held after a successful replay', async ({ page }) => {
  await finishRankedGame(page, 'review');
});

async function finishRankedGame(page: Page, expected: 'verified' | 'review') {
  test.skip(!process.env.VPW_RANKED_TEST, 'Requires the local replay verifier');
  test.setTimeout(420_000);
  const { click, nickname, read, edition } = await launchF14(page, true);
  await page.setViewportSize({ width: 320, height: 360 });
  const submitted = page.waitForResponse(response => response.url().endsWith('/api/rankings')
    && response.request().postDataJSON()?.action === 'submit', { timeout: 370_000 }).catch(() => null);
  let finished = false;
  page.on('request', request => {
    if (request.url().endsWith('/api/player/games') && request.method() === 'POST') finished = true;
  });
  for (let launch = 0; !finished && launch < 110; launch++) {
    // Pull to the physical stop even if the software renderer falls behind.
    await page.keyboard.down('Space');
    await expect.poll(async () => finished || ((await read()).pull ?? 0) > 0.95,
      { intervals: [160], timeout: 15000 }).toBe(true);
    await page.keyboard.up('Space');
    // Exercise ordinary spaced launches and the continuous launcher regression.
    await page.waitForTimeout(expected === 'review' ? 1000 : 6000);
    if (launch % 15 === 0) console.log('F-14 ROM', (await read()).bottom);
  }
  expect(finished).toBe(true);
  await page.keyboard.press('p');
  await click('Quit');
  const response = await submitted;
  if (!response) throw new Error('Expected a ranked submission');
  expect(response.status()).toBe(202);
  // Compare the actual recorded claim against the independently fetched board.
  // Chromium may evict the response body while the table is being unloaded.
  const { score } = response.request().postDataJSON();
  expect(score).toBeGreaterThan(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible({ timeout: 30_000 });
  await expect.poll(async () => {
    const board = await page.request.get('/api/rankings?table=' + edition);
    return (await board.json()).latest;
  }, { intervals: [3000], timeout: 100_000 }).toBe(expected);
  const card = page.getByRole('button', { name: /F-14.*Personal best/ });
  const formattedScore = score.toLocaleString('en-US');
  await expect(card).toContainText('Personal best ' + formattedScore, { timeout: 15_000 });
  await expect(card).toContainText(expected === 'review' ? 'World rank Unranked' : 'World rank #', { timeout: 15_000 });
  // The canvas worker presents after the accessibility tree has changed.
  await page.waitForTimeout(500);
  await page.screenshot({ path: test.info().outputPath('gallery-standing.png') });
  await clickControl(card);
  const standing = page.getByText(new RegExp(nickname + '.*' + score.toLocaleString('en-US')));
  if (expected === 'review') {
    await expect(page.getByText(/Replay under review/)).toBeVisible();
    await expect(standing).toHaveCount(0);
  } else {
    await expect(page.getByText('Last replay verified')).toBeVisible();
    await expect(page.getByText(new RegExp('World #.*Ranked best ' + formattedScore))).toBeVisible();
    await expect(standing).toBeVisible();
  }
  await page.waitForTimeout(500);
  await page.screenshot({ path: test.info().outputPath('global-ranking.png') });
  for (const label of ['Month', 'Week', 'All time']) {
    await click(label);
    await expect(page.getByRole('button', { name: label, exact: true })).toHaveAttribute('aria-pressed', 'true');
    if (expected === 'verified') await expect(standing).toBeVisible();
    else await expect(page.getByText(/Replay under review/)).toBeVisible();
  }
  await click('Profile');
  await click('Competitive profile');
  const row = page.getByRole('button', { name: /F-14.*Score history/ });
  const board = await (await page.request.get('/api/rankings?table=' + edition)).json();
  const rank = expected === 'review' ? 'Unranked' : 'World #' + board.personal.place;
  await expect(row).toContainText(rank);
  await expect(row).toContainText('Personal Best ' + formattedScore);
  await page.waitForTimeout(550);
  await page.screenshot({ path: test.info().outputPath('competitive-profile.png') });
  await clickControl(row);
  await expect(page.getByText('Personal best ' + formattedScore)).toBeVisible();
  await page.setViewportSize({ width: 1280, height: 720 });
  await click('Ranked');
  if (expected === 'verified') {
    await expect(page.getByText(rank + '   /   Ranked best ' + formattedScore)).toBeVisible();
    await expect(page.getByText(new RegExp(formattedScore + '.*First.*New best'))).toBeVisible();
  } else {
    await expect(page.getByText('No verified scores yet')).toBeVisible();
    await expect(page.getByText(formattedScore)).toHaveCount(0);
  }
  await page.waitForTimeout(550);
  await page.screenshot({ path: test.info().outputPath('competitive-history.png') });
  await click('Rankings');
  await expect(page.getByRole('heading', { name: /F-14 Tomcat/ })).toBeVisible();
  await click('Profile');
  await click('Sign out');
  await expect(page.getByLabel('Email address')).toBeVisible();
  await click('Back to the menu');
  await expect(card).toHaveCount(0);
  const profileUrl = '/api/rankings?view=player&nickname=' + nickname;
  expect((await page.request.get(profileUrl)).status()).toBe(401);
  if (expected === 'verified') {
    // A different player has neither the owner's session nor their installed VPB.
    const visitor = await page.context().browser()!.newPage({ baseURL: new URL(page.url()).origin });
    try {
      await visitPublicProfile(visitor, nickname, edition, score, board.personal.place);
    } finally {
      await visitor.close();
    }
  }
  console.log('F-14', expected, score);
}

async function visitPublicProfile(page: Page, player: string, edition: string, score: number, place: number) {
  const { nickname, click, button } = await signIn(page);
  expect(nickname).not.toBe(player);
  const { tables } = await (await page.request.get('/api/rankings')).json();
  const index = tables.findIndex((t: { table: string }) => t.table === edition);
  expect(index).toBeGreaterThanOrEqual(0);
  await click('Rankings');
  for (let i = 0; i < index; i++) {
    await expect(page.getByRole('heading', { name: tables[i].title, exact: true })).toBeVisible();
    await click('Next table');
  }
  await expect(page.getByRole('heading', { name: tables[index].title, exact: true })).toBeVisible();
  await click('Week');
  await expect(button('Week')).toHaveAttribute('aria-pressed', 'true');
  const standing = page.getByRole('button', { name: new RegExp(player + '.*Public profile') });
  await expect(standing).toBeVisible();
  const response = page.waitForResponse(r => r.url().includes('/api/rankings?view=player'));
  await clickControl(standing);
  const data = await (await response).json();
  expect(data).toEqual({
    nickname: player, total: 1, page: 0, pages: 1,
    records: [{ edition, title: expect.stringMatching(/F-14/), score, place }],
  });
  const profile = page.getByRole('heading', { name: player, exact: true });
  await expect(profile).toBeVisible();
  const record = page.getByRole('button', { name: new RegExp('F-14.*World #' + place + '.*Verified best ' + score.toLocaleString('en-US')) });
  await expect(record).toBeVisible();
  await expect(button('Personal')).toHaveCount(0);
  await page.waitForTimeout(550);
  await page.screenshot({ path: test.info().outputPath('public-profile.png') });
  await click('Back to rankings');
  await expect(button('Week')).toHaveAttribute('aria-pressed', 'true');
  await expect(standing).toBeVisible();
  await page.setViewportSize({ width: 1280, height: 720 });
  await clickControl(standing);
  await expect(profile).toBeVisible();
  await clickControl(record);
  await expect(button('All time')).toHaveAttribute('aria-pressed', 'true');
  await expect(standing).toBeVisible();
  await click('Profile');
  await expect(page.getByText(nickname, { exact: true })).toBeVisible();
  await click('Sign out');
  await expect(page.getByLabel('Email address')).toBeVisible();
}
