import { expect, type Page } from '@playwright/test';

export async function startF14Game(page: Page) {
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
    // A physical trough keeps its parked balls alive throughout the game.
    return s.bottom.includes('bALL') && s.balls > 0;
  }, { timeout: 30_000 }).toBe(true);
  return read;
}
