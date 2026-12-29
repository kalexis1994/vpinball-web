// Opt-in browser sessions using real local assets and the normal import path.
import { test, expect } from '@playwright/test';
import { resolve } from 'node:path';
import { mkdirSync, writeFileSync } from 'node:fs';

const rom = process.env.VPW_GBUST_117H;
const fixedResolution = process.env.VPW_FIXED_RESOLUTION === '1';
const tables = [
  ['vpw', process.env.VPW_GHOSTBUSTERS_VPW],
  ['mod', process.env.VPW_GHOSTBUSTERS_MOD],
] as const;
const output = resolve('../target/spike1-test', process.env.VPW_BROWSER_RUN ?? 'browser');
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });

for (const [name, table] of tables) {
  test('SPIKE 1 browser performance ' + name, async ({page, browser}) => {
    test.skip(!rom || !table, 'Set the local Ghostbusters table and ROM paths.');
    test.setTimeout(300_000);
    mkdirSync(output, { recursive: true });
    const errors: string[] = [];
    const loadMemoryMiB: Record<string, number> = {};
    page.on('pageerror', error => errors.push(error.message));
    page.on('crash', () => console.error('Renderer crashed'));
    page.on('console', message => {
      const text = message.text();
      const memory = /^WASM load (\S+) ([\d.]+) MiB$/.exec(text);
      if (memory) {
        loadMemoryMiB[memory[1]] = Number(memory[2]);
        console.log(text);
      }
      if (/\[player\]|GPU adapter|WebGPU|WebGL|panicked|failed|rom '|error:/i.test(text))
        console.log(text.slice(0, 250));
      if (/unreachable|panicked|device lost|out of memory|validation error|could not stream EXR|texture would not decode/i.test(text) && errors.length < 5)
        errors.push(text.slice(0, 250));
    });
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).click();
    await page.getByRole('button', { name: 'Content' }).click();
    const start = Date.now();
    await page.locator('input[type=file]').setInputFiles([resolve(table!), resolve(rom!)]);
    const review = page.getByRole('dialog');
    await review.getByRole('button', { name: /Add all/ }).click({timeout: 90_000});
    await expect(review).toHaveCount(0, {timeout: 60_000});
    await page.getByRole('button', {name: 'Library'}).click();
    const play = page.getByRole('button', {name: 'Play', exact: true});
    await play.waitFor();
    const launch = Date.now();
    console.log('Imported in', launch-start, 'ms');
    await play.click();
    const read = () => page.evaluate(async () => {
      const player = await import('/src/lib/player.ts');
      const loop = await player.loopStats();
      if (!loop?.romRunning) return null;
      const host = await (await import('/src/lib/host.ts')).getHost();
      const dump = JSON.parse(await host.call('telemetryDump', [0.25, 'benchmark']));
      return { wallMs: performance.now(), simMs: dump.tableTimeMs, host: host.kind, ...loop };
    });
    await expect.poll(read, { timeout: 100_000 }).toBeTruthy();
    const loadMs = Date.now() - launch;
    await page.evaluate(async fixed => {
      const player = await import('/src/lib/player.ts');
      if (fixed) await player.setAdaptive(false);
      await player.setTelemetry(true);
    }, fixedResolution);
    console.log('Loaded in', loadMs, 'ms');
    const samples: NonNullable<Awaited<ReturnType<typeof read>>>[] = [];
    const waitForTime = async (deadline: number) => {
      for (;;) {
        const frame = await read();
        if (!frame) throw new Error('The ROM stopped');
        samples.push(frame);
        if (frame.simMs >= deadline) return;
        await page.waitForTimeout(Math.min(500, deadline - frame.simMs));
      }
    };
    await waitForTime(10000);
    for (let i = 0; i < 4; ++i) {
      await page.keyboard.press('5', {delay: 140});
      await page.waitForTimeout(460);
    }
    await waitForTime(14000);
    await page.keyboard.press('1', {delay: 350});
    await waitForTime(16000);
    for (let i = 0; i < 10; ++i) {
      if (i % 3 === 0) await page.keyboard.press('Space', {delay: 800});
      await page.keyboard.press('z', {delay: 100});
      await page.keyboard.press('m', {delay: 120});
      await waitForTime(17000 + i * 1150);
    }
    await waitForTime(30000);
    const telemetry = await page.evaluate(async () => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      return JSON.parse(await host.call('telemetryDump', [30, 'SPIKE 1']));
    });
    await page.screenshot({path: resolve(output, name + '.png')});
    const first = samples.find(sample => sample.simMs >= 16000)!;
    const last = samples.at(-1)!;
    const seconds = (last.wallMs - first.wallMs) / 1000;
    const frames = last.measuredFrames - first.measuredFrames;
    const gameplay = {
      fixedResolution,
      seconds,
      fps: frames / seconds,
      tps: (last.simMs - first.simMs) / seconds,
      boardMsPerFrame: (last.boardMsTotal - first.boardMsTotal) / frames,
      wasmMiB: last.wasmMiB,
      host: last.host,
    };
    const report = { browser: browser.version(), importMs: launch-start, loadMs, loadMemoryMiB, gameplay, samples, telemetry, errors };
    writeFileSync(resolve(output, name + '.json'), JSON.stringify(report));
    console.log('Gameplay', gameplay, errors);
    expect(frames).toBeGreaterThan(0);
    if (fixedResolution) {
      const duringPlay = samples.filter(sample => sample.simMs >= 16000);
      expect(duringPlay.every(sample => sample.sceneWidth === 1280 && sample.sceneHeight === 720)).toBe(true);
    }
    expect(last.boardMsTotal).toBeGreaterThan(first.boardMsTotal);
    expect(last.romName.toLowerCase()).toBe('gbust_117h');
    expect(last.soundRate).toBeGreaterThan(0);
    expect(errors).toEqual([]);
    const serve = telemetry.events.find((event: {kind: string; n: number; on: boolean; t: number}) =>
      event.kind === 'solenoid' && event.n === 1 && event.on && event.t >= 14000);
    expect(serve, 'ROM requested a trough eject').toBeDefined();
    expect(telemetry.samples.balls.some((balls: number[][], index: number) =>
      telemetry.samples.t[index] > serve.t &&
      balls.some(([, y, , vx, vy]) => y < 1000 && Math.hypot(vx, vy) > 3))).toBe(true);
  });
}
