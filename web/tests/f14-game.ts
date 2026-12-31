import { expect, type Page } from '@playwright/test';

export async function startF14Game(page: Page) {
  const read = () => page.evaluate(async () => {
    // A running Vite server can append a revision after rebuilding WASM.
    // Import the active module so the test reads the same player as the game.
    const playerModule = performance.getEntriesByType('resource')
      .find(entry => new URL(entry.name).pathname === '/src/lib/player.ts');
    const { displays, loopStats, plungerPull, telemetryHeld } = await import(playerModule?.name ?? '/src/lib/player.ts');
    const [top, bottom] = await displays();
    return { top, bottom, balls: (await loopStats()).balls, pull: plungerPull(), samples: (await telemetryHeld())[0] };
  });
  await expect.poll(async () => {
    const { top } = await read();
    // The display spells CREDITS as CREDIT5 even at zero credits.
    if (/CREDIT[5S]\s+[1-9]/.test(top)) return true;
    await page.keyboard.press('5', { delay: 150 });
    return false;
  }, { intervals: [2000], timeout: 45_000 }).toBe(true);
  // A busy software renderer can queue keydown and keyup in the same ROM scan.
  // Hold Start for at least 350 ms of machine time during the cold boot.
  const before = (await read()).samples;
  await page.keyboard.down('1');
  try {
    if (before > 0 && before < 1480) {
      await expect.poll(async () => (await read()).samples, { intervals: [100], timeout: 30_000 })
        .toBeGreaterThanOrEqual(before + 18);
    } else {
      await page.waitForTimeout(350);
    }
  } finally {
    await page.keyboard.up('1');
  }
  await expect.poll(async () => {
    const s = await read();
    // A physical trough keeps its parked balls alive throughout the game.
    return s.bottom.includes('bALL') && s.balls > 0 ? 'playing' : s;
  }, { timeout: 75_000 }).toBe('playing');
  return read;
}
