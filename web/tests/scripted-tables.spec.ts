import { clickControl } from './canvas-input';
// Exercise complete local VPX downloads whose rules are implemented in script.
import { test, expect } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { mkdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const output = resolve('../target/scripted-tables');
const fullGame = process.env.VPW_FULL_GAME === '1';
test.describe.configure({ mode: 'parallel' });
const tables = [
  ['jaws', process.env.VPW_JAWS_ZIP],
  ['tna', process.env.VPW_TNA_ZIP],
] as const;
test.use({ viewport: { width: 1280, height: 720 }, launchOptions: { args: ['--enable-gpu'] } });

for (const [name, path] of tables) {
  test((fullGame ? 'finish a scripted game ' : 'import and launch a ball without firmware ') + name, async ({ page }, testInfo) => {
    test.skip(!path, 'Set the path to the local ZIP.');
    test.setTimeout(fullGame ? 600_000 : 180_000);
    mkdirSync(output, { recursive: true });
    const errors = new Set<string>();
    const pack = name === 'tna' && process.env.VPW_TNA_PACK;
    const ultra = name === 'tna' && process.env.VPW_TNA_ULTRA === '1';
    const fixture = ultra ? testInfo.outputPath('tna-ultra.zip') : undefined;
    if (pack) await page.addInitScript(() => {
      // Measure the final mix independently. The stock FullDMD clips are silent.
      const gainConnect = GainNode.prototype.connect;
      GainNode.prototype.connect = function (destination: AudioNode) {
        const result = gainConnect.apply(this, arguments);
        if (destination instanceof AudioDestinationNode) {
          const meter = this.context.createAnalyser();
          gainConnect.call(this, meter);
          const buffer = new Float32Array(meter.fftSize);
          const mix = { peak: 0, audible: 0, clipped: 0 };
          Object.assign(window, { outputLevels: mix });
          setInterval(() => {
            meter.getFloatTimeDomainData(buffer);
            let peak = 0;
            for (const sample of buffer) peak = Math.max(peak, Math.abs(sample));
            mix.peak = Math.max(mix.peak, peak);
            if (peak > 0.0001) mix.audible++;
            if (peak > 1) mix.clipped++;
          }, 40);
        }
        return result;
      } as typeof gainConnect;
      // Observe only the decoded clip's channel, before it joins the mechanical effects.
      const connect = MediaElementAudioSourceNode.prototype.connect;
      MediaElementAudioSourceNode.prototype.connect = function (channel: AudioNode) {
        const result = connect.call(this, channel);
        const analyser = this.context.createAnalyser();
        channel.connect(analyser);
        const samples = new Float32Array(analyser.fftSize);
        const levels = { peak: 0, windows: 0, audible: 0, decoded: 0, muted: false, running: false };
        Object.assign(window, { mediaLevels: levels });
        setInterval(() => {
          const video = this.mediaElement as HTMLVideoElement & { webkitAudioDecodedByteCount?: number };
          levels.running = this.context.state === 'running';
          levels.muted = video.muted;
          levels.decoded = Math.max(levels.decoded, video.webkitAudioDecodedByteCount ?? 0);
          if (!levels.running || video.paused) return;
          analyser.getFloatTimeDomainData(samples);
          let peak = 0;
          for (const sample of samples) peak = Math.max(peak, Math.abs(sample));
          levels.peak = Math.max(levels.peak, peak);
          levels.windows++;
          if (peak > 0.0001) levels.audible++;
        }, 40);
        return result;
      } as typeof connect;
    });
    const capture = (text: string) => {
      if (errors.size < 12 && !errors.has(text)) {
        errors.add(text);
        console.log(text.slice(0, 300));
      }
    };
    page.on('pageerror', error => capture(error.message));
    page.on('console', message => {
      const text = message.text();
      if (message.type() === 'error' || /panicked|script failed|VBScript error|device lost|validation error|PinUp .*unavailable/i.test(text))
        capture(text);
    });
    await page.goto('/');
    await clickControl(page.getByRole('button', { name: 'Settings' }));
    await clickControl(page.getByRole('button', { name: 'Content' }));
    if (fixture) execFileSync('python', ['tests/enable_tna_ultradmd.py', resolve(path!), fixture]);
    try {
      const files = [fixture ?? resolve(path!)];
      if (pack) files.push(resolve(pack));
      await page.locator('input[type=file]').setInputFiles(files);
      const review = page.getByRole('dialog');
      await clickControl(review.getByRole('button', { name: /Add all/ }), 60_000);
      await expect(review).toHaveCount(0, { timeout: 45_000 });
    } finally {
      if (fixture) unlinkSync(fixture);
    }
    await clickControl(page.getByRole('button', { name: 'Library' }));
    await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
    try {
      const pause = page.getByRole('button', { name: /^Pause/i });
      await pause.or(page.getByText(/Error: the table/)).first().waitFor({ timeout: 55_000 });
      await expect(pause).toBeVisible();
      await page.evaluate(async () => (await import('/src/lib/player.ts')).setTelemetry(true));
      await page.waitForTimeout(3000);
      const initialBalls = await page.evaluate(async () => {
        const loop = await (await import('/src/lib/player.ts')).loopStats();
        return loop?.balls;
      });
      expect(initialBalls).toBe(name === 'jaws' ? 4 : 0);
      for (const key of ['5', '5', '1']) {
        await page.keyboard.press(key, { delay: 130 });
        await page.waitForTimeout(500);
      }
      await page.waitForTimeout(2000);
      const history = [];
      const seen = new Set<number>();
      const count = name === 'jaws' ? 5 : 3;
      const recordState = async () => {
        const state = await page.evaluate(async () => {
          const host = await (await import('/src/lib/host.ts')).getHost();
          const read = (key: string, index?: number) => host.call<number>('scriptNumber', [key, index]);
          const player = await read('CurrentPlayer');
          const [active, remaining, live, score] = await Promise.all([
            read('bGameInPlay'), read('BallsRemaining', player), read('BallsOnPlayfield'), read('Score', player),
          ]);
          const display = JSON.parse(await host.call<string>('scriptDisplayStats'));
          if (display.spriteFrames || display.flexFrames) {
            const pixels = await host.call<Uint8Array>('displayImage', [256, 64, true]);
            let bright = 0;
            for (let i = 0; i < pixels.length; i += 4) if (pixels[i] > 170) bright++;
            display.bright = bright;
          }
          display.audio = Reflect.get(window, 'mediaLevels');
          display.mix = Reflect.get(window, 'outputLevels');
          return { player, active, remaining, live, score, display };
        });
        history.push(state);
        writeFileSync(resolve(output, name + '-game.json'), JSON.stringify(history));
        if (state.active && !seen.has(state.remaining)) {
          console.log(name, state);
          seen.add(state.remaining);
          await page.screenshot({ path: resolve(output, name + '-' + state.remaining + '.png') });
        }
        if (pack && state.display.clip?.startsWith('dmd_drain/') && state.display.frames > 0) {
          await page.screenshot({ path: resolve(output, name + '-bonus.png') });
        }
        return state;
      };
      // A short first ball can drain while the launch smoke test is still running.
      if (fullGame) await recordState();
      for (let i = 0; i < 3; i++) {
        await page.keyboard.press('Space', { delay: 950 });
        await page.waitForTimeout(1100);
        await page.keyboard.press('z', { delay: 150 });
        await page.keyboard.press('m', { delay: 150 });
        if (fullGame) await recordState();
      }
      const result = await page.evaluate(async () => {
        const loop = await (await import('/src/lib/player.ts')).loopStats();
        const host = await (await import('/src/lib/host.ts')).getHost();
        const dump = JSON.parse(await host.call('telemetryDump', [30, 'scripted']));
        return { loop, dump };
      });
      writeFileSync(resolve(output, name + '.json'), JSON.stringify({ ...result, errors: [...errors] }));
      console.log(name, result.loop?.fps, result.loop?.balls, result.loop?.notice);
      expect(result.loop?.romRunning).toBe(false);
      // Ignore the four captive balls that Jaws creates during Init.
      expect(result.dump.samples.balls.some((balls: number[][]) =>
        balls.slice(initialBalls).some(([, y, , vx, vy]) =>
          y < 1000 && Math.hypot(vx, vy) > 3))).toBe(true);
      expect([...errors]).toEqual([]);
      if (fullGame) {
        for (let turn = 0; turn < 240; turn++) {
          const state = await recordState();
          if (!state.active || errors.size) break;
          await page.keyboard.press('Space', { delay: 960 });
          await page.waitForTimeout(1000);
        }
        expect([...errors]).toEqual([]);
        expect([...seen].filter(n => n > 0)).toEqual(Array.from({ length: count }, (_, i) => count - i));
        expect(history.at(-1)?.active).toBe(0);
        expect(history.at(-1)?.remaining).toBe(0);
        expect(history.some(state => state.score > 0)).toBe(true);
        if (name === 'jaws') {
          expect(history.at(-1)?.display.spriteFrames).toBeGreaterThan(5);
          expect(history.some(state => state.display.bright > 50)).toBe(true);
          expect(history.at(-1)?.display.updates).toBeGreaterThan(0);
          expect(history.at(-1)?.display.completed).toBeGreaterThan(0);
        } else {
          expect(history.some(state => state.display.captions > 0)).toBe(true);
          if (ultra) {
            // PinUp owns the HUD. Check the independent dot matrix output as well.
            const displays = history.map(state => state.display);
            expect(displays.every(d => d.flex.running && d.flex.missingFonts === 0)).toBe(true);
            expect(displays.at(-1).flexFrames).toBeGreaterThan(10);
            expect(history.some(({ score, display }) => {
              const [points, reactor, ball] = display.flex.labels;
              return display.flex.scene === 'scoreboard' && display.bright > 50
                && score > 0 && points === score.toLocaleString('en-US')
                && /^Reactor Val:\d+$/.test(reactor) && /^Ball [123]$/.test(ball);
            })).toBe(true);
            expect(displays.some(d => d.bright > 50 && d.flex.labels[0]?.includes('BONUS'))).toBe(true);
            // The rules leave game mode before the attract sequence shows GAME OVER.
            await expect.poll(async () => {
              const { display } = await recordState();
              return display.flex.labels.includes('GAME OVER') && display.bright > 50;
            }, { timeout: 30_000, intervals: [250] }).toBe(true);
          }
          if (pack) {
            const audio = history.at(-1)?.display.audio;
            expect(audio?.running).toBe(true);
            expect(audio?.muted).toBe(false);
            expect(audio?.windows).toBeGreaterThan(30);
            expect(audio?.decoded).toBeGreaterThan(0);
            expect(history.at(-1)?.display.mix?.audible).toBeGreaterThan(10);
            expect(history.some(s => s.display.labels > 0 && s.display.page === 1)).toBe(true);
            expect(history.at(-1)?.display.frames).toBeGreaterThan(30);
            expect(history.some(s => s.display.clip?.startsWith('dmd_camera/'))).toBe(true);
            expect(history.some(s => s.display.clip?.startsWith('dmd_drain/'))).toBe(true);
          }
        }
      }
    } finally {
      await page.screenshot({ path: resolve(output, name + '.png') });
    }
  });
}
