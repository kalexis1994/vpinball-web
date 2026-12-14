import { basename, resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';

test('import a real table and its ROM, start the machine and play', async ({ page }) => {
  const table = process.env.VPW_TABLE;
  const rom = process.env.VPW_ROM;
  test.skip(!table && !rom, 'Set VPW_TABLE and VPW_ROM to a matching pair.');
  if (!table || !rom) throw new Error('Provide both VPW_TABLE and VPW_ROM.');
  test.setTimeout(180_000);
  const set = basename(rom).replace(/\.zip$/i, '').toLowerCase();
  await page.goto('/');
  await page.getByRole('button', { name: /^Content/i }).click();
  await page.locator('input[type=file]').setInputFiles([resolve(table), resolve(rom)]);
  const review = page.getByRole('dialog');
  await expect(review.getByText(/· available/)).toBeVisible({ timeout: 45_000 });
  await review.getByRole('button', { name: /Add all/ }).click();
  await expect(review).toHaveCount(0, { timeout: 30_000 });
  await page.getByRole('button', { name: 'Back to the menu' }).click();
  await page.getByRole('button', { name: /^Play/i }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const read = () => page.evaluate(async () => {
    const { loopStats } = await import('/src/lib/player.ts');
    return loopStats();
  });
  await expect.poll(async () => {
    const loop = await read();
    return loop?.romRunning && loop.romName.toLowerCase() === set && loop.fps > 0;
  }, { timeout: 90_000 }).toBe(true);
  // Exercise the same pause control as a phone, including adapters without
  // GPU timestamps. Avoid mistaking CPU submission time for GPU time.
  const panel = page.getByRole('complementary', { name: 'Performance monitor' });
  const toggle = async () => {
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: /performance monitor/i }).click();
    await page.getByRole('button', { name: 'Resume' }).click();
  };
  await expect(panel).toHaveCount(0);
  await toggle();
  await expect(panel).toContainText('Hz physics');
  await expect.poll(async () => (await read()).renderMs).toBeGreaterThan(0);
  const sample = await read();
  expect(sample.sceneWidth).toBeGreaterThan(0);
  expect(sample.sceneHeight).toBeGreaterThan(0);
  expect(sample.stepMs).toBeGreaterThanOrEqual(0);
  expect(sample.syncMs).toBeGreaterThanOrEqual(0);
  if (sample.gpuMs !== undefined) expect(sample.gpuMs).toBeGreaterThanOrEqual(0);
  await toggle();
  await expect(panel).toHaveCount(0);
  await expect.poll(async () => (await read()).gpuMs).toBeUndefined();
  if (set === 't2_l8') {
    test.setTimeout(600_000);
    await playTerminator2(page);
    return;
  }
  const before = (await read()).handlerCalls;
  for (const key of ['5', '1', 'Space', 'z', 'm']) {
    await page.keyboard.down(key);
    await page.waitForTimeout(key === 'Space' ? 600 : 100);
    await page.keyboard.up(key);
  }
  await expect.poll(async () => (await read()).handlerCalls).toBeGreaterThan(before);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: /resume/i })).toBeVisible();
});

// Addresses from tomlogic/pinball-memory-maps, maps/williams/wpc/t2_l8.map.json.
// Read the firmware through the same save path the player uses between visits.
async function t2State(page: Page) {
  return page.evaluate(async () => {
    const { saveMachineState, loopStats } = await import('/src/lib/player.ts');
    const { readMachineState } = await import('/src/lib/library.ts');
    await saveMachineState();
    const ram = await readMachineState('t2_l8');
    if (ram?.length !== 8192) throw new Error('Expected 8 KiB of WPC RAM');
    const score = Array.from(ram.slice(5936, 5941), b => b.toString(16).padStart(2, '0')).join('');
    return {
      credits: ram[7315], ball: ram[1040], over: ram[135] !== 0, players: ram[6036],
      score: Number(score), ballsInScene: (await loopStats()).balls,
    };
  });
}

async function playTerminator2(page: Page) {
  await expect.poll(async () => {
    await page.keyboard.press('5', { delay: 120 });
    const s = await t2State(page);
    return s.over && s.credits >= 1 && s.credits <= 10 ? s.credits : 0;
  }, { intervals: [1600], timeout: 120_000 }).toBeGreaterThanOrEqual(1);
  await expect.poll(async () => {
    const s = await t2State(page);
    if (s.over) await page.keyboard.press('1', { delay: 350 });
    return s.players === 1 && s.ball === 1 && !s.over;
  }, { intervals: [1600], timeout: 60_000 }).toBe(true);

  const served = new Set<number>();
  let finalScore = 0;
  await expect.poll(async () => {
    const s = await t2State(page);
    if (!s.over && s.ballsInScene > 0 && !served.has(s.ball)) {
      console.log('served', s);
      served.add(s.ball);
    }
    if (s.over) {
      finalScore = s.score;
      return true;
    }
    await page.keyboard.press('Space', { delay: 120 });
    return false;
  }, { intervals: [800], timeout: 400_000 }).toBe(true);
  expect([...served]).toEqual([1, 2, 3]);
  expect(finalScore).toBeGreaterThan(0);
  console.log('t2_l8 completed', { balls: [...served], finalScore });
}
