import { clickControl } from './canvas-input';
import { expect, type Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { capturePreview } from './cabinet-captures';

// Observe the production player's existing RPC channel. Test requests use
// negative IDs, leaving the engine's positive sequence and the ROM untouched.
export function observePlayer() {
  let id = 0;
  let player: Worker;
  const original = Worker.prototype.postMessage;
  Worker.prototype.postMessage = function (message, ...rest) {
    if (message?.op === 'start') player = this;
    return original.call(this, message, ...rest);
  };
  const call = (op: string, args: unknown[] = []) => new Promise<any>((resolve, reject) => {
    const key = --id;
    function reply({ data }: MessageEvent) {
      if (data.kind !== 'reply' || data.id !== key) return;
      player.removeEventListener('message', reply);
      if (data.ok) resolve(data.value);
      else reject(new Error(data.error));
    }
    player.addEventListener('message', reply);
    player.postMessage({ op, args, id: key });
  });
  const decoded = { audio: 0, video: 0, errors: 0, audible: 0 };
  const connect = GainNode.prototype.connect;
  GainNode.prototype.connect = function (destination: AudioNode) {
    const result = connect.apply(this, arguments);
    if (destination instanceof AudioDestinationNode) {
      const meter = this.context.createAnalyser();
      connect.call(this, meter);
      const samples = new Float32Array(meter.fftSize);
      setInterval(() => {
        meter.getFloatTimeDomainData(samples);
        if (samples.some(v => Math.abs(v) > 0.0001)) decoded.audible++;
      }, 100);
    }
    return result;
  } as typeof connect;
  const observed = new WeakSet<HTMLMediaElement>();
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    if (observed.has(this)) return play.call(this);
    observed.add(this);
    this.addEventListener('error', () => decoded.errors++);
    this.addEventListener('timeupdate', () => {
      if (this.currentTime > 0) decoded[this instanceof HTMLAudioElement ? 'audio' : 'video']++;
    });
    return play.call(this);
  };
  Object.assign(window, { call, decoded });
}

async function sample(page: Page, name: string) {
  return page.evaluate(async name => {
    const { call, decoded } = window as any;
    const read = (field: string, index?: number) => call('scriptNumber', [field, index]);
    const player = await read('CurrentPlayer');
    const [active, remaining, live, score, lane, match, loop, stats] = await Promise.all([
      read('bGameInPlay'), read('BallsRemaining', player),
      read(name === 'nirvana' ? 'BallsInGame' : 'BallsOnPlayfield'), read('Score', player),
      read('bBallInPlungerLane'), read('bShowMatch'), call('loopStats'), call('scriptDisplayStats'),
    ]);
    const display = JSON.parse(stats);
    const pixels = await call('displayImage', [128, 32, true]);
    let bright = 0;
    for (let i = 0; i < pixels.length; i += 4) if (Math.max(pixels[i], pixels[i+1], pixels[i+2]) > 80) bright++;
    return { active, remaining, live, score, lane, match, bright, decoded, display, balls: loop?.balls };
  }, name);
}

export async function playOffline(page: Page, name: string, output: string) {
  await clickControl(page.getByRole('button', { name: 'Library' }));
  if (process.env.VPW_CABINET_SHOTS) await capturePreview(page, process.env.VPW_CABINET_SHOTS, name);
  await clickControl(page.getByRole('button', { name: 'Play', exact: true }));
  await expect(page.getByRole('button', { name: /^Pause/ })).toBeVisible({ timeout: 100000 });
  if (name !== 'tna') await expect.poll(async () => (await sample(page, name)).bright, { timeout: 40000 }).toBeGreaterThan(20);
  await page.waitForTimeout(3000);
  await page.keyboard.press('p');
  await expect(page.getByRole('button', { name: /^Resume/ })).toBeVisible();
  await page.keyboard.press('p');
  await expect(page.getByRole('button', { name: /^Pause/ })).toBeVisible();
  for (const camera of ['overhead', 'front', 'perspective']) {
    await page.keyboard.press('c');
    await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('vpw.settings') ?? '{}').camera)).toBe(camera);
  }
  for (const key of ['5', '5', '1']) {
    await page.keyboard.press(key, { delay: 130 });
    await page.waitForTimeout(450);
  }
  const history = [];
  const balls = new Set<number>();
  for (let turn = 0; turn < 320; turn++) {
    const state = await sample(page, name);
    history.push(state);
    writeFileSync(output + '.json', JSON.stringify(history));
    if (state.active && state.remaining > 0 && !balls.has(state.remaining)) {
      console.log(name, 'remaining', state.remaining, 'score', state.score);
      balls.add(state.remaining);
    }
    if (balls.size && !state.active && !state.match && (name !== 'got' || state.display.flex.labels.includes('GAME OVER'))) break;
    if (!balls.size && turn > 12) throw new Error('Start was not acknowledged');
    if (name !== 'got' || (state.active && (state.lane || (state.live && turn % 5 === 0)))) {
      await page.keyboard.press('Space', { delay: 960 });
    }
    if (turn === 4 || turn === 6) {
      await page.keyboard.press('z', { delay: 150 });
      await page.keyboard.press('m', { delay: 150 });
    }
    await page.waitForTimeout(state.match ? 100 : 850);
  }
  const end = history.at(-1)!;
  console.log(name, 'end', end.active, end.remaining, Math.max(...history.map(s => s.score)), end.decoded);
  await page.screenshot({ path: output + '.png' });
  expect([...balls]).toEqual([3, 2, 1]);
  expect(end).toMatchObject({ active: 0, remaining: 0 });
  expect(end.decoded.errors).toBe(0);
  expect(end.decoded.audible).toBeGreaterThan(10);
  expect(history.some(s => s.score > 0)).toBe(true);
  if (name === 'tna') {
    expect(end.display.frames).toBeGreaterThan(30);
    expect(history.some(s => s.display.captions > 0)).toBe(true);
    expect(history.some(s => s.display.clip?.startsWith('dmd_drain/'))).toBe(true);
  } else {
    expect(end.display.flexFrames).toBeGreaterThan(10);
    expect(end.display.flex.missingFonts).toBe(0);
    expect(history.some(s => s.score > 0 && s.active && s.bright > 20)).toBe(true);
  }
  if (name === 'opm') expect(end.display.flex.videoFrames).toBeGreaterThan(10);
  if (name === 'got') expect(end.display.flex.labels).toContain('GAME OVER');
  if (name === 'nirvana') {
    expect(end.decoded.audio).toBeGreaterThan(0);
    expect(end.display.panels.find(p => p.id === 12)).toMatchObject({ parent: 0 });
    expect(end.display.panels.find(p => p.id === 13).frames).toBeGreaterThan(10);
    expect(history.some(s => s.display.composition.window)).toBe(true);
  }
  if (name !== 'got') expect(end.decoded.video).toBeGreaterThan(0);
}
