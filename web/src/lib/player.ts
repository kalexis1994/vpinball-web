// The page's side of the player, wherever the player runs.
//
// The worker and the main thread expose the same operations through host.ts.
// Share in-flight requests to avoid loading large tables twice.

import { getHost, type PlayerHost } from './host';
import { connectInput } from './input';
import type { Loop, SceneStats } from './hostShared';
import {
  BAKE_VERSION,
  readBake,
  readMachineState,
  readRom,
  readTableValues,
  writeBake,
  writeMachineState,
  writeTableValues,
  type GiBake,
} from './library';
import BakeWorker from './bake.worker?worker';
import { provideLibraries } from './scripts';
import type { BakeRequest, BakeResponse } from './bake.worker';
import { CAMERA_VIEWS, type CameraView, type Environment } from './settings';
import type { ParsedTable, RomInfo } from './types';

export interface LoadStats extends SceneStats {
  bytes: number;
  fetchMs: number;
}

/** The host once it has resolved, for the few reads that cannot afford to
 * await. See {@link plungerPull}. */
let live: PlayerHost | null = null;
/** The host with the script libraries already handed over. */
let ready: Promise<PlayerHost> | null = null;
/** Resolves once the player has been started at least once. The calls below
 * that only make sense against a running player wait on this. */
let started: Promise<void> | null = null;
/** Key of the loaded table, so the work is not repeated. */
interface LoadedTable {
  ranked: boolean;
  key: string;
  stats: Promise<LoadStats>;
  bake: (signal: AbortSignal) => Promise<void>;
  tracing?: AbortController;
  baked?: boolean;
}
let loaded: LoadedTable | null = null;

/** The host, remembered for the synchronous reads. */
function host(): Promise<PlayerHost> {
  return getHost().then((h) => {
    live = h;
    return h;
  });
}

// A back door for the terminal, in development only: any player op, straight
// from the console. `__vpw.call('displayImage', [512, 128])` is how a bug
// that only shows on one machine gets diagnosed on that machine.
if (import.meta.env.DEV) {
  (window as unknown as Record<string, unknown>).__vpw = {
    call: (op: string, args: unknown[] = []) => host().then((h) => h.call(op, args)),
  };
}

/**
 * Holds the shooter rod where a finger is holding it, from 0 at rest to 1 drawn
 * all the way back.
 *
 * Synchronous, and for the same reason as {@link plungerPull}: it is called
 * from a pointer-move handler, which can fire many times a frame.
 */
export function holdPlunger(travel: number): void {
  live?.holdPlunger(travel);
}

/**
 * Photographs the machine for the library's card, as JPEG bytes.
 *
 * One frame, drawn from the front with the full renderer whatever the player
 * happens to be looking at, and scaled down to a card. `null` when there is
 * no player or the canvas would not give its picture up.
 *
 * Cheap enough to do on every load and pointless to: see the caller, which
 * only asks for tables that brought no screenshot of their own.
 */
export async function shoot(): Promise<Uint8Array | null> {
  const h = await host();
  return h.call<Uint8Array | null>('shoot', []);
}

/** Lets go of a rod that was being held. The shot comes from where it is. */
export function releasePlunger(): void {
  live?.releasePlunger();
}

/**
 * How far the shooter rod is drawn back, from 0 to 1, or `null` if there is
 * nothing to ask.
 *
 * Synchronous, unlike everything else here, because it is read once per
 * animation frame by the on-screen plunger and a promise per frame to fetch one
 * float is a promise per frame too many. On the worker path the position is
 * pushed to the page every frame, so this reads a cached number; it answers
 * `null` until the host has resolved, which is exactly the period during which
 * there is no table anyway.
 */
export function plungerPull(): number | null {
  return live?.plungerPull() ?? null;
}

/** Hands the bundled libraries to the player. Idempotent. */
async function provideHostLibraries(h: PlayerHost): Promise<void> {
  if ((await h.call<number>('scriptLibraryCount')) > 0) return;
  const pending: Promise<void>[] = [];
  provideLibraries((name, text) => {
    pending.push(h.call('addScriptLibrary', [name, text]));
  });
  await Promise.all(pending);
}

/**
 * Hands the player the ROM this table needs, if the library has it.
 *
 * It has to happen before `loadTable`, because the table's script asks for its
 * machine while it is being loaded — `Controller.Run` runs inside `Table1_Init`.
 * A table whose ROM is missing still loads: the ball rolls, the flippers work,
 * and nothing scores, which is the honest outcome rather than a failure.
 */
async function provideRom(h: PlayerHost, rom: RomInfo | undefined, scopedZip?: Blob): Promise<void> {
  await h.call('clearRoms');
  runningSet = null;
  // Both of these used to be silent, and both leave the player with a table
  // that renders, rolls a ball, takes a coin and starts nothing — because the
  // rules of the game are on a board that was never handed over.
  if (!rom?.name) {
    console.warn('[player] this table did not say which ROM it needs');
    return;
  }
  if (scopedZip || !rom.embedded) {
    const zip = scopedZip ?? (await readRom(rom.name)) ?? (await devRom(rom.name));
    if (!zip) {
      console.warn(`[player] import ${rom.name}.zip to start the machine`);
      return;
    }
    if (h.kind === 'worker') {
      await h.call('addRomBlob', [rom.name, zip]);
    } else {
      // FileReaderSync is only available in workers.
      await h.call('addRom', [rom.name, new Uint8Array(await zip.arrayBuffer())]);
    }
  }

  // And the machine's own memory, so it is the same machine as last time,
  // settings and high scores included.
  const saved = await readMachineState(rom.name);
  if (saved) await h.call('restoreMachineState', [rom.name, saved]);
  runningSet = rom.name;
}

/**
 * The ROM the dev server has, for the `/debug` route.
 *
 * Only in development, and only as a fallback: it is what makes going to
 * `/debug` give you a whole machine without loading anything into IndexedDB
 * first. In a build this is dead code and the bundler drops it.
 */
async function devRom(set: string): Promise<Blob | null> {
  if (!import.meta.env.DEV) return null;
  try {
    const r = await fetch(`/debug-assets/roms/${set}.zip`);
    if (!r.ok) return null;
    return await r.blob();
  } catch {
    return null;
  }
}

/** The set the player is running, for saving its memory afterwards. */
let runningSet: string | null = null;

/**
 * Saves the machine's memory back to the library.
 *
 * Worth calling when the player stops or the page is hidden: the alternative
 * is a machine that forgets its high scores every time.
 */
export async function saveMachineState(): Promise<void> {
  if (!started || loaded?.ranked) return;
  const h = await host();
  // Two different memories and only one of them belongs to the machine: the
  // ROM's battery-backed RAM, and whatever the *table's script* put away with
  // `SaveValue`. A table with no ROM has only the second, so neither can be
  // skipped because the other is missing.
  if (loaded) {
    const pairs = await h.call<string[]>('tableValues');
    if (pairs.length > 0) await writeTableValues(loaded.key.split('|')[0], pairs);
  }
  if (!runningSet) return;
  const data = await h.call<Uint8Array | undefined>('machineState');
  if (data) await writeMachineState(runningSet, data);
}

/** The one canvas the player ever draws into. */
let canvasEl: HTMLCanvasElement | null = null;

/**
 * The player's canvas, the same element every time.
 *
 * Reuse the same surface across the menu and the table. A WebGL context
 * belongs to one canvas and a worker transfer can only happen once.
 */
export function playerCanvas(): HTMLCanvasElement {
  if (!canvasEl) {
    canvasEl = document.createElement('canvas');
    canvasEl.id = 'playfield';
  }
  return canvasEl;
}

/**
 * Starts the player on the canvas, or moves it there.
 *
 * Every call reaches the host's `start`. With {@link playerCanvas} the element
 * is the same one every visit, so this usually amounts to "you are already
 * there, wake up" — but only the player's side can tell, and the answer has to
 * stay correct if the element ever does change.
 *
 * What is memoised is the expensive half: choosing the host, fetching the wasm
 * and handing over the script libraries. Those are the same whatever canvas is
 * in front of us.
 */
export function startPlayer(canvas: HTMLCanvasElement): Promise<void> {
  ready ??= (async () => {
    const h = await host();
    await provideHostLibraries(h);
    return h;
  })();
  // Serialize starts so concurrent callers share one renderer.
  const attach = async () => {
    const playerHost = await ready!;
    await playerHost.start(canvas);
    if (new URLSearchParams(window.location.search).get('reflection') === 'full') {
      await playerHost.call('setReflectionCache', [false]);
    }
  };
  const attached = (starting ?? Promise.resolve()).then(attach, attach);
  starting = attached;
  started ??= attached;
  return attached;
}

/** The start in flight, so a second one waits for it. */
let starting: Promise<void> | null = null;

/**
 * Wires the keyboard and the pointer to the player. Returns the unwiring.
 * Re-exported so the component that mounts the canvas has one module to talk
 * to; the wiring itself lives in `input.ts`.
 */
export { connectInput };

/**
 * Tells the player nobody is looking at it, so a worker-side loop can hold the
 * clocks the way the main-thread loop does when its canvas leaves the
 * document. Safe to call before anything started.
 */
export function hidePlayer(): void {
  live?.setVisible(false);
}

/**
 * Forgets the last table that was loaded, so the next ask reloads it.
 *
 * Called when a ROM arrives. Handing a machine over *after* the table has
 * loaded does nothing: the script has already run, already asked for a
 * controller, and already been told there is not one. Only loading the table
 * again makes that ask happen a second time.
 */
export function forgetLoadedTable(): void {
  loaded?.tracing?.abort();
  loaded = null;
  setBakeStep('idle');
}

/**
 * Fetches a table and loads it into the player.
 *
 * `key` identifies the table **and the machine it was loaded with**: asking
 * twice for the same pair returns the promise from the first call instead of
 * redoing the work.
 *
 * The machine is part of the key because it is part of the answer. Loading a
 * table without its ROM and then loading the ROM used to leave the player with
 * the first result for ever — a table that renders and rolls a ball and starts
 * no game, with the machine sitting in storage unused until the page was
 * reloaded.
 */
export function loadTable(
  key: string,
  fetchBytes: () => Promise<Uint8Array>,
  rom?: RomInfo,
  fetchBackglass?: () => Promise<Uint8Array | undefined>,
  fetchFlexMedia?: () => Promise<Uint8Array | undefined>,
  scopedZip?: Blob,
  scripts = '{}',
  rankedSeed?: number,
): Promise<LoadStats> {
  const cacheKey = `${key}|${rom?.name ?? ''}|${rankedSeed ?? ''}`;
  if (loaded?.key === cacheKey) return loaded.stats;
  forgetLoadedTable();

  const stats = (async () => {
    const h = await host();
    if (rankedSeed) {
      await h.call('clearRoms');
      runningSet = null;
    } else await provideRom(h, rom, scopedZip);
    await h.call('setTableLibraries', [scripts]);
    const t0 = performance.now();
    const bytes = await fetchBytes();
    const fetchMs = performance.now() - t0;

    // The bytes are moved, not copied: on the worker path this is 111 MB that
    // would otherwise exist twice while the copy is in flight.
    const size = bytes.byteLength;
    // What this table saved last time, before it is loaded: a table reads its
    // own values inside `Init`, which runs as part of the load.
    await h.call('restoreTableValues', [rankedSeed ? [] : await readTableValues(key)]);
    const glass = await fetchBackglass?.();
    const transfer = [bytes.buffer as ArrayBuffer];
    if (glass) transfer.push(glass.buffer as ArrayBuffer);
    const media = await fetchFlexMedia?.();
    if (media) transfer.push(media.buffer as ArrayBuffer);
    const s = await h.call<SceneStats>('loadTable', [bytes, glass, media, rankedSeed], transfer);
    return { ...s, bytes: size, fetchMs };
  })();

  loaded = { key: cacheKey, stats, ranked: !!rankedSeed,
    bake: signal => ensureGiBake(signal, key, fetchBytes, rom, scopedZip, scripts) };
  // If it fails, forget it so it can be retried.
  stats.catch(() => {
    if (loaded?.stats === stats) forgetLoadedTable();
  });
  return stats;
}

/** Rust requests tracing on launch or resume. Keep completed maps resident
 * across preset changes and release the worker if its result is no longer needed. */
export function setGiBakeEnabled(enabled: boolean): void {
  const table = loaded;
  if (!table || table.baked) return;
  if (!enabled) {
    table.tracing?.abort();
    table.tracing = undefined;
    setBakeStep('idle');
    return;
  }
  if (table.tracing) return;
  const controller = new AbortController();
  table.tracing = controller;
  void table.bake(controller.signal).then(() => {
    if (!controller.signal.aborted) table.baked = true;
  }).catch(error => {
    if (!controller.signal.aborted) console.warn('[bake] the GI bake failed:', error);
  }).finally(() => {
    if (!controller.signal.aborted) {
      table.tracing = undefined;
      setBakeStep('done');
    }
  });
}

/**
 * What the light bake is doing.
 *
 * `reading` is fetching the table a second time for the baker, `tracing` is
 * the worker at work, `applying` is handing the lightmaps to the player.
 */
export type BakeStep = 'idle' | 'reading' | 'tracing' | 'applying' | 'done';

let bakeStep: BakeStep = 'idle';
const bakeWatchers = new Set<(step: BakeStep) => void>();

function setBakeStep(step: BakeStep) {
  bakeStep = step;
  for (const watch of bakeWatchers) watch(step);
}

/**
 * Says what the light bake is doing, now and whenever it changes.
 *
 * This work outlives the loading curtain on purpose — the table is playable
 * long before its light is traced, and holding the machine shut until it is
 * would be minutes of black screen for something that arrives on its own. So
 * the screen needs a way to keep saying that something is still happening,
 * which is what this is for. Returns the way to stop listening.
 */
export function onBake(watch: (step: BakeStep) => void): () => void {
  bakeWatchers.add(watch);
  watch(bakeStep);
  return () => {
    bakeWatchers.delete(watch);
  };
}

/**
 * Sees to it that the table's GI lightmaps are installed: from IndexedDB if a
 * past visit traced them, from the bake worker if not — in which case they are
 * also put away for every visit after.
 */
async function ensureGiBake(
  signal: AbortSignal,
  key: string,
  fetchBytes: () => Promise<Uint8Array>,
  rom?: RomInfo,
  scopedZip?: Blob,
  scripts = '{}',
): Promise<void> {
  const h = await host();
  signal.throwIfAborted();
  setBakeStep('reading');

  const apply = (bake: GiBake) =>
    bake.layers > 0
      ? h
          .call('applyGiBake', [
            bake.width,
            bake.height,
            bake.layers,
            new Uint8Array(bake.data),
            bake.groups,
          ])
          .then(() => console.debug(`[bake] GI lightmaps on: ${bake.layers} groups`))
      : Promise.resolve();

  const cached = await readBake(key);
  signal.throwIfAborted();
  if (cached) {
    setBakeStep('applying');
    await apply(cached);
    return;
  }

  // A fresh copy of the table: the load transferred its own away. And the
  // ROM beside it, so the baker can boot the machine and watch which lamps
  // it switches together instead of guessing from names.
  const bytes = await fetchBytes();
  signal.throwIfAborted();
  const zip = scopedZip ?? (rom?.name && !rom.embedded ? ((await readRom(rom.name)) ?? (await devRom(rom.name))) : null);
  signal.throwIfAborted();
  setBakeStep('tracing');
  const result = await new Promise<BakeResponse>((resolve, reject) => {
    // A worker per bake, and gone straight after: it holds a wasm instance
    // and the whole table, which is not a thing to keep around idle.
    const worker = new BakeWorker();
    signal.addEventListener('abort', () => {
      worker.terminate();
      reject(signal.reason);
    }, { once: true });
    worker.onmessage = (e: MessageEvent<BakeResponse>) => {
      worker.terminate();
      resolve(e.data);
    };
    worker.onerror = (e) => {
      worker.terminate();
      reject(new Error(e.message || 'the bake worker crashed'));
    };
    const request: BakeRequest = {
      key,
      scripts,
      bytes: bytes.buffer as ArrayBuffer,
      rom: rom?.name && zip ? { name: rom.name, zip } : undefined,
    };
    const transfer: ArrayBuffer[] = [bytes.buffer as ArrayBuffer];
    worker.postMessage(request, transfer);
  });
  signal.throwIfAborted();
  if (!result.ok) throw new Error(result.error);
  setBakeStep('applying');

  const bake: GiBake = {
    version: BAKE_VERSION,
    width: result.width,
    height: result.height,
    layers: result.layers,
    data: result.data,
    groups: result.groups,
  };
  // Stored even when there was nothing to bake, so a table with no GI string
  // is not re-parsed on every visit to find that out again.
  await writeBake(key, bake);
  signal.throwIfAborted();
  await apply(bake);
}

export type { Loop };

export async function setPerformanceMonitor(enabled: boolean): Promise<void> {
  await (await host()).call('setPerformanceMonitor', [enabled]);
}

/** The state of the last second, or `null` if the player never started. */
export async function loopStats(): Promise<Loop | null> {
  if (!started) return null;
  return (await host()).call<Loop | null>('loopStats');
}

/** Puts a new ball in front of the plunger, clearing any tilt. */
export async function newBall(): Promise<void> {
  if (!started) return;
  await (await host()).call('newBall');
}

/**
 * Presses or releases one of the table's keys.
 *
 * The same path a real key takes, which is the point: the on-screen buttons are
 * not a second input system, they are a second way of pressing the same keys —
 * so the table's script sees `Table1_KeyDown` either way and nothing downstream
 * has to know a finger was involved.
 */
export async function pressKey(code: string, pressed: boolean): Promise<void> {
  if (!started) return;
  await (await host()).call('pressKey', [code, pressed]);
}

/** Lets go of everything. For a touch that was cancelled, or leaving the game. */
export async function releaseAllKeys(): Promise<void> {
  if (!started) return;
  await (await host()).call('releaseAllKeys');
}

// -- where the player looks from ---------------------------------------------

/**
 * Moves the camera to one of the named views.
 *
 * Safe to call before a table is loaded and safe to call with a view the player
 * does not know: the setting is stored in `localStorage`, so it can outlive the
 * version of the page that wrote it, and a camera left where it is beats a
 * table that will not start.
 */
export async function setCameraView(view: CameraView): Promise<void> {
  if (!started) return;
  await (await host()).call('setCameraView', [view]);
}

/** Where it is looking from now, or `null` before the player has started. */
export async function cameraView(): Promise<CameraView | null> {
  if (!started) return null;
  const name = await (await host()).call<string>('cameraView');
  return CAMERA_VIEWS.includes(name as CameraView) ? (name as CameraView) : null;
}

/**
 * The player's day/night, 0 to 1, or `null` for the table's own lighting.
 * Plenty of tables are authored dark on purpose; this is the same override
 * Visual Pinball's own settings carry.
 */
export async function setDayNight(brightness: number | null): Promise<void> {
  if (!started) return;
  await (await host()).call('setDayNight', [brightness ?? -1]);
}

/** The bar's environment map, fetched once and kept: switching rooms twice
 * should not download the room twice. */
let roomBytes: Promise<Uint8Array> | null = null;

/**
 * Puts the machine in a room, or back in the table's own light.
 *
 * The room is a Radiance `.hdr` the page ships (`public/env/`); the map is
 * fetched on first use and cached for the session. A copy crosses to the
 * player each time — transferring the cached buffer would consume it.
 */
export async function setEnvironment(env: Environment): Promise<void> {
  if (!started) return;
  const h = await host();
  if (env === 'table') {
    await h.call('setEnvironment', [new Uint8Array(0)]);
    return;
  }
  roomBytes ??= fetch(`${import.meta.env.BASE_URL}env/bar.hdr`)
    .then((r) => {
      if (!r.ok) throw new Error(`the room's map answered ${r.status}`);
      return r.arrayBuffer();
    })
    .then((b) => new Uint8Array(b));
  try {
    const bytes = await roomBytes;
    const copy = bytes.slice();
    const on = await h.call<boolean>('setEnvironment', [copy], [copy.buffer as ArrayBuffer]);
    if (on) console.debug('[env] the room is on');
    else console.warn('[env] the player declined the room (no table yet, or the map did not decode)');
  } catch (e) {
    roomBytes = null;
    console.warn('[env] the room did not load:', e);
  }
}

/**
 * Switches the flat engine: the table photographed once and played as
 * pictures, with only the ball, the flippers and the display in real 3D —
 * for machines whose GPU cannot afford the full render. The bake spreads
 * over a couple of seconds of play; the switch is seamless when it lands.
 */
export async function setFlat(on: boolean): Promise<void> {
  if (!started) return;
  await (await host()).call('setFlat', [on]);
}

/**
 * Switches the resolution governor: on, it trades pixels for frames on a
 * machine that cannot have both; off, the picture stays sharp whatever the
 * frame rate does.
 */
export async function setAdaptive(on: boolean): Promise<void> {
  if (!started) return;
  await (await host()).call('setAdaptive', [on]);
}

/**
 * The balance between the machine's sound board and the table's mechanics,
 * each 0 to 1 and both under the master volume. Applied inside the game,
 * where the two are mixed — the page's own gain node knows only the master.
 */
export async function setMix(machine: number, table: number): Promise<void> {
  if (!started) return;
  const h = await host();
  await h.call('setMachineVolume', [machine]);
  await h.call('setTableVolume', [table]);
}

/**
 * Holds the game still, or lets it go on. See the player's `setPaused`: the
 * physics and the machine stop together and the last frame stays up.
 */
export async function setPaused(on: boolean): Promise<void> {
  if (!started) return;
  await (await host()).call('setPaused', [on]);
}

/**
 * Ends the game: the machine, the ball and the scene are dropped.
 *
 * The memoised load goes with them, so the next visit reads the table again
 * rather than handing back the one that was just quit — which is the
 * difference between "quit" and "went to look at the menu".
 */
export async function stopTable(): Promise<void> {
  if (!started) return;
  await (await host()).call('stopTable');
  forgetLoadedTable();
  runningSet = null;
}


/** Where the playfield is on screen: `[left, top, width, height]`, in
 * fractions of the canvas, or `null` when there is no table. What the score
 * panel uses to sit in the gutter beside the table rather than on it. */
export async function playfieldRect(): Promise<[number, number, number, number] | null> {
  if (!started) return null;
  const r = await (await host()).call<Float32Array>('playfieldRect');
  return r.length === 4 ? [r[0], r[1], r[2], r[3]] : null;
}

/** Where the machine's head is on screen: `[left, top, width, height]`, in
 * fractions of the canvas, or `null` when it is not in shot. */
export async function backboxRect(): Promise<[number, number, number, number] | null> {
  if (!started) return null;
  const r = await (await host()).call<Float32Array>('backboxRect');
  return r.length === 4 ? [r[0], r[1], r[2], r[3]] : null;
}

/**
 * The two rows of the machine's score display, as text.
 *
 * A System 11 has no screen: it has two rows of fourteen characters, the top
 * one alphanumeric and the bottom one seven-segment. What comes back is what
 * they spell.
 */
export async function displays(): Promise<[string, string]> {
  if (!started) return ['', ''];
  const rows = await (await host()).call<string[]>('displays');
  return [rows[0] ?? '', rows[1] ?? ''];
}

// -- the rolling record ------------------------------------------------------

/** How many seconds a mark takes with it. */
export const TELEMETRY_WINDOW_S = 30;

/** Starts or stops keeping the rolling record. */
export async function setTelemetry(on: boolean): Promise<void> {
  if (!started) return;
  await (await host()).call('setTelemetry', [on]);
}

/** Samples and edges currently held, as `[samples, events]`. */
export async function telemetryHeld(): Promise<[number, number]> {
  if (!started) return [0, 0];
  const held = await (await host()).call<Uint32Array>('telemetryHeld');
  return [held[0] ?? 0, held[1] ?? 0];
}

export interface Mark {
  /** File name it was saved under. */
  name: string;
  /** Bytes of JSON. */
  size: number;
  /** Where the dev server put it, if it took it. */
  savedTo: string | null;
}

/**
 * Marks this instant and takes the seconds before it out of the record.
 *
 * Two deliveries, because the two failure modes are different. The **download**
 * always works and needs nobody's cooperation, but it lands in whatever folder
 * the browser downloads to and somebody then has to carry the file. The
 * **POST** only works against the dev server, and when it does the file is
 * already sitting in the repo, which is the difference between "send me this"
 * and "have a look".
 */
export async function mark(seconds = TELEMETRY_WINDOW_S): Promise<Mark | null> {
  if (!started) return null;
  const h = await host();

  const at = new Date();
  const json = await h.call<string | undefined>('telemetryDump', [seconds, at.toISOString()]);
  if (!json) return null;

  // `2026-08-22T04-19-07` — colons are not allowed in a file name on Windows,
  // and the browser silently renames the download rather than saying so.
  const stamp = at.toISOString().replace(/[:.]/g, '-').replace(/Z$/, '');
  const name = `telemetry-${stamp}.json`;

  const blob = new Blob([json], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  // Not straight away: revoking it before the browser has read it cancels the
  // download, and whether it has is not something the page gets told.
  setTimeout(() => URL.revokeObjectURL(url), 60_000);

  let savedTo: string | null = null;
  try {
    const r = await fetch(`/debug-telemetry/${encodeURIComponent(name)}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: json,
    });
    if (r.ok) savedTo = (await r.text()).trim();
  } catch {
    // No dev server, or it is not serving this. The download already happened.
  }

  return { name, size: blob.size, savedTo };
}

export type { ParsedTable };
