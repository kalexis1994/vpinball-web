import { expect, test } from '@playwright/test';
import { resolve } from 'node:path';

test('a standalone PinUp pack stores separately and decodes multiple GIF frames', async ({ page }) => {
  const path = process.env.VPW_TNA_PACK;
  test.skip(!path, 'Set VPW_TNA_PACK to the local PuP archive.');
  test.setTimeout(120_000);
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Content' }).click();
  await page.locator('input[type=file]').setInputFiles(resolve(path!));
  const review = page.getByRole('dialog');
  await review.getByRole('button', { name: /Add all/ }).click();
  await expect(review).toHaveCount(0, { timeout: 45_000 });
  const result = await page.evaluate(async () => {
    const { listRoms, listPacks, readPack, storePack } = await import('/src/lib/library.ts');
    const { listZip } = await import('/src/lib/archive.ts');
    const { PinUpImages } = await import('/src/platform/pinUpImages.ts');
    const archive = await readPack('tna');
    const files = new Map((await listZip(archive)).map(e => [e.path.toLowerCase().slice(4), e]));
    const packs = await listPacks();
    const roms = await listRoms();
    const frames = new Set<number>();
    const images = new PinUpImages({
      async call(op: string, [key, width, height, pixels]: [string, number, number, Uint8Array]) {
        if (op !== 'pinUpImageFrame' || key !== 'gif/ballsave.gif' || width !== 480 || height !== 270) return;
        let hash = 0;
        for (let i = 0; i < pixels.length; i += 61) hash = (hash * 31 + pixels[i]) | 0;
        frames.add(hash);
      },
    }, archive, files);
    images.update([{ path: 'gif/ballsave.gif', interval: 40 }]);
    for (let i = 0; frames.size < 2 && i < 100; i++) await new Promise(r => setTimeout(r, 100));
    images.update([]);
    await storePack('tna');
    return { packs, roms, frames: frames.size, remaining: await listPacks() };
  });
  expect(result.packs).toEqual(['tna']);
  expect(result.roms).toEqual([]);
  expect(result.frames).toBeGreaterThan(1);
  expect(result.remaining).toEqual([]);
});
