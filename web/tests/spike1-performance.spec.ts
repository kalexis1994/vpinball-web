import { clickControl } from './canvas-input';
// Opt-in browser sessions using real local assets and the normal import path.
import { test, expect } from '@playwright/test';
import { resolve } from 'node:path';
import { mkdirSync, writeFileSync } from 'node:fs';

const ghostbustersRom = process.env.VPW_GBUST_117H;
const fixedResolution = process.env.VPW_FIXED_RESOLUTION === '1';
const tables = [
  ['vpw', process.env.VPW_GHOSTBUSTERS_VPW, ghostbustersRom, 'gbust_117h', 1],
  ['mod', process.env.VPW_GHOSTBUSTERS_MOD, ghostbustersRom, 'gbust_117h', 1],
  ['primus', process.env.VPW_PRIMUS_TABLE, process.env.VPW_PRIMUS_104, 'primus_104', 6],
  ['pabst', process.env.VPW_PABST_TABLE, process.env.VPW_PABST_102, 'pabst_102', 6],
  ['whoa-nellie', process.env.VPW_WHOA_NELLIE_TABLE, process.env.VPW_WNBJM_155, 'wnbjm_155', 6],
] as const;
const output = resolve('../target/spike1-test', process.env.VPW_BROWSER_RUN ?? 'browser');
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });

for (const [name, table, rom, expectedSet, troughCoil] of tables) {
  const hasReels = name === 'primus' || name === 'pabst' || name === 'whoa-nellie';
  test('SPIKE 1 browser performance ' + name, async ({page, browser}) => {
    test.skip(!rom || !table, 'Set the local SPIKE 1 table and ROM paths.');
    test.setTimeout(300_000);
    mkdirSync(output, { recursive: true });
    const errors: string[] = [];
    const backglass = name === 'whoa-nellie' ? process.env.VPW_WHOA_NELLIE_BACKGLASS : undefined;
    let panel = '';
    const loadMemoryMiB: Record<string, number> = {};
    page.on('pageerror', error => errors.push(error.message));
    page.on('crash', () => console.error('Renderer crashed'));
    page.on('console', message => {
      const text = message.text();
      if (/DirectB2S loaded|Mechanical backglass loaded/.test(text)) {
        panel = text;
        console.log(text);
      }
      const memory = /^WASM load (\S+) ([\d.]+) MiB$/.exec(text);
      if (memory) {
        loadMemoryMiB[memory[1]] = Number(memory[2]);
        console.log(text);
      }
      if (/\[player\]|GPU adapter|WebGPU|WebGL|panicked|failed|rom '|error:/i.test(text))
        console.log(text.slice(0, 250));
      if (/unreachable|panicked|device lost|out of memory|validation error|could not stream EXR|texture would not decode|VBScript error|Init failed|SPIKE 1 .* stopped/i.test(text) && errors.length < 5)
        errors.push(text.slice(0, 250));
    });
    await page.goto('/');
    await clickControl(page.getByRole('button', { name: 'Settings' }));
    await clickControl(page.getByRole('button', { name: 'Content' }));
    const start = Date.now();
    const inputs = [resolve(table!), resolve(rom!)];
    if (backglass) inputs.push(resolve(backglass));
    await page.locator('input[type=file]').setInputFiles(inputs);
    const review = page.getByRole('dialog');
    await clickControl(review.getByRole('button', { name: /Add all/ }), 90_000);
    await expect(review).toHaveCount(0, {timeout: 60_000});
    await clickControl(page.getByRole('button', {name: 'Library'}));
    const play = page.getByRole('button', {name: 'Play', exact: true});
    await play.waitFor();
    const launch = Date.now();
    console.log('Imported in', launch-start, 'ms');
    await clickControl(play);
    const read = () => page.evaluate(async checkReels => {
      const player = await import('/src/lib/player.ts');
      const loop = await player.loopStats();
      if (!loop?.romRunning) return null;
      const host = await (await import('/src/lib/host.ts')).getHost();
      const dump = JSON.parse(await host.call('telemetryDump', [0.25, 'benchmark']));
      const reels = checkReels ? await Promise.all(
        ['ShownCredits', 'ShownBall', 'ShownScore', 'ShownGameOver', 'B2SOnALT'].map(key => host.call<number>('scriptNumber', [key])),
      ) : undefined;
      return { wallMs: performance.now(), simMs: dump.tableTimeMs, host: host.kind, reels, ...loop };
    }, hasReels);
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
    // A wall-clock press can collapse into a single frame when the
    // simulation falls behind. Hold cabinet switches on the board clock.
    const pressForTicks = async (key: string, ticks: number) => {
      await page.keyboard.down(key);
      try {
        const held = await read();
        if (!held) throw new Error('ROM stopped during key press');
        await waitForTime(held.simMs + ticks);
      } finally {
        await page.keyboard.up(key);
      }
    };
    const insertCredit = async (atMs: number) => {
      await waitForTime(atMs);
      for (let i = 0; i < 4; ++i) {
        await pressForTicks('5', 140);
        await waitForTime(samples.at(-1)!.simMs + 460);
      }
      await waitForTime(atMs + 4000);
      if (!hasReels) return;
      // The cabinet script delays each coin switch by 750 ms. Confirm
      // that the credit reel has actually advanced before pressing Start.
      const credited = () => (samples.at(-1)?.reels?.[0] ?? 0) > 0;
      while (!credited() && samples.at(-1)!.simMs < atMs + 8000 && !errors.length) {
        await waitForTime(samples.at(-1)!.simMs + 250);
      }
      expect(credited(), 'credit on the reel before Start').toBe(true);
    };
    await insertCredit(10000);
    await pressForTicks('1', 350);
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
    expect(last.romName.toLowerCase()).toBe(expectedSet);
    expect(last.soundRate).toBeGreaterThan(0);
    expect(errors).toEqual([]);
    const serve = telemetry.events.find((event: {kind: string; n: number; on: boolean; t: number}) =>
      event.kind === 'solenoid' && event.n === troughCoil && event.on && event.t >= 14000);
    expect(serve, 'ROM requested a trough eject').toBeDefined();
    expect(telemetry.samples.balls.some((balls: number[][], index: number) =>
      telemetry.samples.t[index] > serve.t &&
      balls.some(([, y, , vx, vy]) => y < 1000 && Math.hypot(vx, vy) > 3))).toBe(true);
    if (!hasReels) return;
    expect(panel).toContain(backglass ? 'DirectB2S loaded: 5 reels' : 'Mechanical backglass loaded');
    expect(samples.some(s => Math.abs(s.reels?.[4] ?? 0) === 1), 'B2S.Server active').toBe(true);
    for (const coil of [1, 2, 3, 4]) {
      expect(telemetry.events.some((event: {kind: string; n: number; on: boolean; t: number}) =>
        event.t > serve.t && event.kind === 'solenoid' && event.n === coil && event.on),
      'flipper coil ' + coil).toBe(true);
    }
    expect(samples.some(s => s.simMs > serve.t && s.reels?.[1] === 1)).toBe(true);
    if (process.env.VPW_FULL_GAME !== '1') return;

    // The backbox lamps are driven by the board. Wait for Game Over after
    // actual ball changes, rather than assuming the factory ball count.
    const history = samples.filter(s => s.simMs > serve.t).map(s => ({ ms: s.simMs, reels: s.reels! }));
    const balls = new Set(history.filter(s => s.reels[3] === 0).map(s => s.reels[1]).filter(n => n > 0));
    for (let turn = 0; turn < 110 && !errors.length; turn++) {
      const frame = await read();
      if (!frame?.reels) throw new Error('Lost the SPIKE 1 board or backbox');
      const [, ball, score, gameOver] = frame.reels;
      history.push({ ms: frame.simMs, reels: frame.reels });
      writeFileSync(resolve(output, name + '-game.json'), JSON.stringify(history));
      if (gameOver === 0 && ball > 0 && !balls.has(ball)) {
        balls.add(ball);
        console.log('Ball', ball, 'score', score);
      }
      if (balls.size >= 3 && gameOver === 1) break;
      await page.keyboard.press('Space', { delay: 850 });
      await page.waitForTimeout(750);
    }
    await page.screenshot({ path: resolve(output, name + '-end.png') });
    expect(errors).toEqual([]);
    expect([...balls].slice(0, 3)).toEqual([1, 2, 3]);
    expect(history.some(s => s.reels[3] === 0 && s.reels[2] > 0)).toBe(true);
    expect(history.at(-1)?.reels[3]).toBe(1);
    console.log('Game Over', history.at(-1));
    // Let the attract sequence render again before asking for another game.
    // Starting immediately skips the logo animation and its decompression.
    const idleUntil = history.at(-1)!.ms + 25000;
    await insertCredit(idleUntil);
    const startMs = samples.at(-1)!.simMs;
    await pressForTicks('1', 350);
    // The reels must return to zero before a new game. Wait for the
    // ball-in-play lamp instead of guessing the duration of the reset.
    const ready = () => samples.at(-1)!.reels?.[1] === 1 && samples.at(-1)!.reels?.[3] === 0;
    while (!ready() && samples.at(-1)!.simMs < startMs + 12000 && !errors.length) {
      await waitForTime(samples.at(-1)!.simMs + 250);
    }
    await waitForTime(samples.at(-1)!.simMs + 1000);
    const restartEvents = await page.evaluate(async () => {
      const host = await (await import('/src/lib/host.ts')).getHost();
      return JSON.parse(await host.call('telemetryDump', [20, 'restart'])).events;
    });
    const restart = samples.filter(s => s.simMs >= idleUntil).map(s => ({ ms: s.simMs, reels: s.reels }));
    writeFileSync(resolve(output, name + '-restart.json'), JSON.stringify({ startMs, restart, restartEvents, errors }));
    await page.screenshot({ path: resolve(output, name + '-restart.png') });
    expect(errors).toEqual([]);
    expect(ready(), 'first ball lit and Game Over off after restart').toBe(true);
    const eject = restartEvents.find((event: {kind: string; n: number; on: boolean; t: number}) =>
      event.t >= startMs && event.kind === 'solenoid' && event.n === troughCoil && event.on);
    expect(eject, 'second game requested a trough eject').toBeDefined();
    expect(restartEvents.some((event: {kind: string; n: number; closed: boolean; t: number}) =>
      event.t >= eject.t && event.kind === 'switch' && event.n === 17 && !event.closed),
    'ball left the trough in the second game').toBe(true);
  });
}
