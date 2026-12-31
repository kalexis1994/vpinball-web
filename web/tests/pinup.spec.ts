import { clickControl } from './canvas-input';
import { expect, test } from '@playwright/test';
import { resolve } from 'node:path';

test('a standalone PinUp pack stores separately and decodes multiple GIF frames', async ({ page }) => {
  const path = process.env.VPW_TNA_PACK;
  test.skip(!path, 'Set VPW_TNA_PACK to the local PuP archive.');
  test.setTimeout(120_000);
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
  await page.locator('input[type=file]').setInputFiles(resolve(path!));
  const review = page.getByRole('dialog');
  await clickControl(review.getByRole('button', { name: /Add all/ }));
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

test('PinUp routes an audible local clip through the table and master gains', async ({ page }) => {
  const path = process.env.VPW_TNA_PACK;
  test.skip(!path, 'Set VPW_TNA_PACK to the local PuP archive.');
  test.setTimeout(120_000);
  await page.goto('/');
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
  await page.locator('input[type=file]').setInputFiles(resolve(path!));
  const review = page.getByRole('dialog');
  await clickControl(review.getByRole('button', { name: /Add all/ }));
  await expect(review).toHaveCount(0, { timeout: 45_000 });
  const levels = await page.evaluate(async () => {
    const { readPack } = await import('/src/lib/library.ts');
    const { listZip, readZipEntry } = await import('/src/lib/archive.ts');
    const { audio, startAudio, stopAudio } = await import('/src/lib/audio.ts');
    const { updateSettings } = await import('/src/lib/settings.ts');
    const archive = await readPack('tna');
    // The FullDMD clips have no signal. Use the pack's audible backglass
    // clip as an independent control, without adding a trigger to the game.
    const entry = (await listZip(archive)).find(e => e.name === 'nuclear_explosion_frame.mp4');
    const data = await readZipEntry(archive, entry);
    const video = document.createElement('video');
    video.src = URL.createObjectURL(new Blob([data], { type: 'video/mp4' }));
    let meter: AnalyserNode;
    const connect = GainNode.prototype.connect;
    GainNode.prototype.connect = function (node: AudioNode) {
      if (node instanceof AudioDestinationNode) {
        meter = this.context.createAnalyser();
        connect.call(this, meter);
      }
      return connect.apply(this, arguments);
    } as typeof connect;
    await startAudio();
    const engine = await audio();
    const channel = engine.connectMedia(video);
    GainNode.prototype.connect = connect;
    try {
      const sample = async (volume: number, table: number, clip: number) => {
        channel.setVolume(clip);
        updateSettings({ volume, volumeTable: table });
        video.currentTime = 1;
        await video.play();
        await new Promise(r => setTimeout(r, 260));
        const samples = new Float32Array(meter.fftSize);
        let peak = 0;
        for (let i = 0; i < 10; i++) {
          meter.getFloatTimeDomainData(samples);
          for (const value of samples) peak = Math.max(peak, Math.abs(value));
          await new Promise(r => setTimeout(r, 30));
        }
        video.pause();
        return peak;
      };
      return {
        reference: await sample(0.5, 1, 100),
        reduced: await sample(0.5, 1, 50),
        mutedTable: await sample(0.5, 0, 100),
        mutedMaster: await sample(0, 1, 100),
      };
    } finally {
      video.pause();
      URL.revokeObjectURL(video.src);
      channel.close();
      await stopAudio();
    }
  });
  console.log('PinUp output levels', levels);
  expect(levels.reference).toBeGreaterThan(0.05);
  expect(levels.reference).toBeLessThan(1);
  expect(levels.reduced / levels.reference).toBeGreaterThan(0.35);
  expect(levels.reduced / levels.reference).toBeLessThan(0.65);
  expect(levels.mutedMaster).toBeLessThan(0.001);
  expect(levels.mutedTable).toBeLessThan(0.001);
});
