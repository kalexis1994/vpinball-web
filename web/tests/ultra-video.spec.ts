import { clickControl } from './canvas-input';
import { test, expect } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });

for (const [extension, mime] of [['webm', 'video/webm;codecs=vp8'], ['mp4', 'video/mp4;codecs=avc1.42E01E']]) {
  test('UltraDMD plays local ' + extension + ' under labels and releases it on cancellation', async ({ page }) => {
    test.skip(process.env.VPW_ULTRA_VIDEO !== '1', 'Generate the local UltraDMD VPX fixture first.');
    test.setTimeout(120_000);
    await exerciseVideo(page, extension, mime);
  });
}

async function exerciseVideo(page: import('@playwright/test').Page, extension: string, mime: string) {
  const output = resolve('../target/scripted-tables', extension);
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', msg => {
    if (msg.type() === 'error' || /FlexDMD .*unavailable|panicked|Init failed/i.test(msg.text())) errors.push(msg.text());
  });
  await page.goto('/');
  // Encode alternating solid colors in Chrome. No downloaded or table media.
  const data = await page.evaluate(async mimeType => {
    const canvas = document.createElement('canvas');
    canvas.width = 128;
    canvas.height = 32;
    const ctx = canvas.getContext('2d')!;
    const stream = canvas.captureStream(20);
    const recorder = new MediaRecorder(stream, { mimeType });
    const chunks: Blob[] = [];
    recorder.ondataavailable = e => chunks.push(e.data);
    const done = new Promise<void>(resolve => { recorder.onstop = () => resolve(); });
    recorder.start();
    for (let frame = 0; frame < 32; frame++) {
      ctx.fillStyle = frame % 12 < 6 ? '#00ff00' : '#0000ff';
      ctx.fillRect(0, 0, 128, 32);
      await new Promise(resolve => setTimeout(resolve, 55));
    }
    recorder.stop();
    await done;
    stream.getTracks().forEach(track => track.stop());
    return [...new Uint8Array(await new Blob(chunks).arrayBuffer())];
  }, mime);
  mkdirSync(resolve(output, 'Example.UltraDMD'), { recursive: true });
  writeFileSync(resolve(output, 'Example.UltraDMD/sample.' + extension), Buffer.from(data));
  const contents = ['Example.vpx', 'Example.UltraDMD'];
  if (extension === 'webm') {
    // Exercise explicit placement independently of any downloaded pack or artwork.
    const option = resolve(output, 'Example/Options/Custom');
    mkdirSync(option, { recursive: true });
    mkdirSync(resolve(output, 'Example/Background'), { recursive: true });
    writeFileSync(resolve(output, 'Example/Background/sample.webm'), Buffer.from(data));
    writeFileSync(resolve(output, 'Example/displays.pup'), '[]');
    writeFileSync(resolve(option, 'Displays.pup'), JSON.stringify({
      Displays: [{ Target: 'Backglass', X: 480, Y: 540, W: 960, H: 270 }],
    }));
    writeFileSync(resolve(option, 'screens.pup'), '2,Backglass,Background,sample.webm,1,ForceBack,,');
    for (const name of ['triggers.pup', 'playlists.pup']) writeFileSync(resolve(option, name), 'Header');
    contents.push('Example');
  }
  execFileSync('python', ['-m', 'zipfile', '-c', 'Example.zip', ...contents], { cwd: output });
  await clickControl(page.getByRole('button', { name: 'Settings' }));
  await clickControl(page.getByRole('button', { name: 'Content' }));
  await page.locator('input[type=file]').setInputFiles(resolve(output, 'Example.zip'));
  const dialog = page.getByRole('dialog');
  await clickControl(dialog.getByRole('button', { name: /Add all/ }), 30_000);
  await expect(dialog).toHaveCount(0);
  await clickControl(page.getByRole('button', { name: 'Library' }));
  await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
  await expect(page.getByRole('button', { name: /^Pause/i })).toBeVisible({ timeout: 45_000 });
  const sample = () => page.evaluate(async () => {
    const host = await (await import('/src/lib/host.ts')).getHost();
    const { flex, composition } = JSON.parse(await host.call<string>('scriptDisplayStats'));
    const rgba = await host.call<Uint8Array>('displayImage', [128, 32, true]);
    const requests = JSON.parse(await host.call<string>('flexVideoRequests'));
    let textPixels = 0;
    for (let i = 0; i < rgba.length; i += 4) if (rgba[i] > 150) textPixels++;
    return { ...flex, green: rgba[1], blue: rgba[2], textPixels, requests, composition };
  });
  let green = false, blue = false;
  await expect.poll(async () => {
    const frame = await sample();
    green ||= frame.green > 180;
    blue ||= frame.blue > 180;
    return { green, blue, labels: frame.labels, decoded: frame.videoFrames > 3, text: frame.textPixels > 30, errors };
  }, { timeout: 15_000, intervals: [100] }).toEqual({ green: true, blue: true, labels: ['VIDEO', 'TEST'], decoded: true, text: true, errors: [] });
  await page.screenshot({ path: resolve(output, 'ultra-video.png') });
  await page.keyboard.press('p');
  await expect(page.getByRole('button', { name: /^Resume/i })).toBeVisible();
  await page.waitForTimeout(300);
  const paused = await sample();
  await page.waitForTimeout(350);
  expect((await sample()).videoFrames).toBe(paused.videoFrames);
  await page.keyboard.press('p');
  await expect.poll(async () => (await sample()).videoFrames).toBeGreaterThan(paused.videoFrames);
  await page.keyboard.press('z', { delay: 150 });
  await expect.poll(sample).toMatchObject({ scene: 'scoreboard', labels: ['1,234,567', '987', 'BALL 1', 'FREE PLAY'], requests: [] });
  if (extension === 'webm') {
    await expect.poll(async () => (await sample()).composition).toMatchObject({
      window: [0.25, 0.5, 0.5, 0.25], scoreCount: 1, scoreLast: true, glass: expect.any(Array),
    });
  } else {
    expect((await sample()).composition.window).toBeNull();
  }
  expect(errors).toEqual([]);
  await page.screenshot({ path: resolve(output, 'ultra-scoreboard.png') });
}
