import { createHash } from 'node:crypto';
import { createReadStream, readdirSync, readFileSync } from 'node:fs';
import { basename, resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';

test('import a real table and its ROM, start the machine and play', async ({ page }) => {
  const table = process.env.VPW_TABLE;
  const rom = process.env.VPW_ROM;
  const embedded = process.env.VPW_EMBEDDED_SET;
  test.skip(!table && !rom && !embedded, 'Provide a table with embedded or external firmware.');
  if (!table || Boolean(rom) === Boolean(embedded)) throw new Error('Specify a table and exactly one firmware source.');
  test.setTimeout(180_000);
  const set = (embedded ?? basename(rom!).replace(/\.zip$/i, '')).toLowerCase();
  const scripts = process.env.VPW_TEST_SCRIPTS;
  const verifyScripts = scripts ? await useScriptDirectory(page, resolve(scripts)) : undefined;
  await page.goto('/');
  await page.getByRole('button', { name: /^Content/i }).click();
  const files = [resolve(table)];
  if (rom) files.push(resolve(rom));
  if (process.env.VPW_ALTERNATE_ROM) files.push(resolve(process.env.VPW_ALTERNATE_ROM));
  await page.locator('input[type=file]').setInputFiles(files);
  const review = page.getByRole('dialog');
  await expect(review.getByText(/· available/)).toBeVisible({ timeout: 45_000 });
  if (embedded) await expect(review.getByText(/· embedded/)).toBeVisible();
  if (set === 'tom_13') {
    await expect(review.getByText(/tom_13\.zip · available/)).toHaveClass('badge-ok');
  }
  if (set === 'tom_14hb') {
    await expect(review.locator('.badge-warn')).toContainText('tom_13.zip');
  }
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
  verifyScripts?.();
  if (process.env.VPW_EXPECT_DCS === '1' || process.env.VPW_EXPECT_ROM_AUDIO === '1') {
    await expect.poll(async () => {
      const loop = await read();
      return loop.soundBoard && loop.soundRate > 0;
    }, { timeout: 60_000, message: 'The ROM must start its sound board output' }).toBe(true);
  }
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
  await expect(panel).toContainText(/Hz physics 10\.[89]/);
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
  // Other VPX layouts can use the same firmware with different ramp heights.
  const f14 = set === 'f14_l1' && await isF14Fixture(table);
  if (f14) {
    expect(sample.physicsProfile).toBe('10.8');
    await launchF14(page);
  }
  const before = (await read()).handlerCalls;
  const keys = f14 ? ['z', 'm'] : ['5', '1', 'Space', 'z', 'm'];
  for (const key of keys) {
    await page.keyboard.down(key);
    await page.waitForTimeout(key === 'Space' ? 600 : 100);
    await page.keyboard.up(key);
  }
  await expect.poll(async () => (await read()).handlerCalls).toBeGreaterThan(before);
  await page.keyboard.press('Escape');
  const pause = page.getByRole('dialog', { name: /paused/i });
  const resume = pause.getByRole('button', { name: 'Resume' });
  await expect(resume).toBeFocused();
  const frozen = (await read()).handlerCalls;
  await page.keyboard.press('ArrowDown');
  const monitor = pause.getByRole('button', { name: /performance monitor/i });
  await expect(monitor).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(monitor).toHaveAttribute('aria-pressed', 'true');
  await page.setViewportSize({ width: 375, height: 740 });
  await expect.poll(async () => (await resume.boundingBox())?.width ?? 1000).toBeLessThan(375);
  await page.keyboard.press('Shift+Tab');
  await expect(resume).toBeFocused();
  expect((await read()).handlerCalls).toBe(frozen);
  await page.keyboard.press('Enter');
  await expect(pause).toHaveCount(0);
  await expect.poll(async () => (await read()).handlerCalls).toBeGreaterThan(frozen);
  await page.keyboard.press('Escape');
  await pause.getByRole('button', { name: 'Quit' }).click();
  await expect(page.getByRole('button', { name: /^Content/ })).toBeVisible();
});

// Compare a reference checkout in the Vite test server without changing the
// bundle on disk. Both the bake worker and the player import this module.
async function useScriptDirectory(page: Page, dir: string) {
  const files = readdirSync(dir).filter(name => /\.vbs$/i.test(name));
  expect(files.map(name => name.toLowerCase())).toContain('core.vbs');
  const libraries = files.map(name => [name, readFileSync(resolve(dir, name), 'utf8')]);
  let requests = 0;
  await page.route(/\/src\/lib\/scripts\.ts(\?.*)?$/, route => {
    requests++;
    return route.fulfill({
      contentType: 'text/javascript',
      body: `export const LIBRARIES = Object.fromEntries(${JSON.stringify(libraries)});
             export function provideLibraries(add) {
               for (const [name, text] of Object.entries(LIBRARIES)) add(name, text);
             }`,
    });
  });
  console.log('Testing', files.length, 'scripts from', dir);
  return () => expect(requests, 'Vite script library override was not loaded').toBeGreaterThan(0);
}

async function isF14Fixture(path: string) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest('hex') === '6ad08131f0fb6f9ac9c349a4247038872c3008bab455c8631e5a04642ecf7adf';
}

// Check the ROM's own display and the ball's flight after a full pull.
// A running CPU and active timers alone can also mean attract mode.
async function launchF14(page: Page) {
  const read = () => page.evaluate(async () => {
    const { displays, loopStats, plungerPull } = await import('/src/lib/player.ts');
    const [top, bottom] = await displays();
    return { top, bottom, balls: (await loopStats()).balls, pull: plungerPull() };
  });
  await expect.poll(async () => {
    const { top } = await read();
    // The display spells CREDITS as CREDIT5 even at zero credits.
    if (/CREDIT[5S]\s+[1-9]/.test(top)) return true;
    await page.keyboard.press('5', { delay: 150 });
    return false;
  }, { intervals: [2000], timeout: 45_000 }).toBe(true);
  await page.keyboard.press('1', { delay: 350 });
  await expect.poll(async () => {
    const s = await read();
    return s.bottom.includes('bALL') && s.balls === 1;
  }, { timeout: 30_000 }).toBe(true);

  // Let the ball roll from the trough to the rod before drawing it back.
  const samples = () => page.evaluate(async () => {
    const { telemetryHeld } = await import('/src/lib/player.ts');
    return (await telemetryHeld())[0];
  });
  // The player has recorded a sample every 20 ms since the table loaded.
  const served = await samples();
  await expect.poll(samples, { timeout: 30_000 }).toBeGreaterThan(served + 150);
  const pull = await samples();
  await page.keyboard.down('Space');
  await expect.poll(samples, { intervals: [100], timeout: 15_000 }).toBeGreaterThan(pull + 45);
  await expect.poll(async () => (await read()).pull, { timeout: 15_000 }).toBeGreaterThan(0.95);
  const release = await samples();
  await page.keyboard.up('Space');
  await expect.poll(samples, { timeout: 30_000 }).toBeGreaterThan(release + 75);
  const flight = await page.evaluate(async first => {
    const { __vpw } = window as unknown as { __vpw: { call(op: string, args: unknown[]): Promise<string> } };
    const dump = JSON.parse(await __vpw.call('telemetryDump', [30, 'F-14 launch']));
    const offset = dump.samplesHeld - dump.samples.balls.length;
    const balls: number[][] = dump.samples.balls.slice(first - 1 - offset).flat();
    const y = balls.map(b => b[1]);
    return { startY: y[0], minY: Math.min(...y), maxZ: Math.max(...balls.map(b => b[2])) };
  }, release);
  console.log('F-14 launch', flight);
  expect(flight.startY).toBeGreaterThan(1800);
  expect(flight.minY).toBeLessThan(600);
  expect(flight.maxZ).toBeGreaterThan(60);
}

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
