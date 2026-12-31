import type { Replay } from './inputs';

// Screening is deliberately conservative. Neither high scores, short reaction
// times nor simultaneous flippers are evidence of automated play on their own.
const switches = new Set(['KeyZ', 'KeyM', 'ShiftLeft', 'ShiftRight', 'Space']);
type Pulse = { tick: number; held: number };

function repeats(pulses: Pulse[]) {
  const end = pulses.length - 1;
  // Require at least twelve full cycles and six seconds of exact timing.
  // Check individual switches so unrelated cabinet events do not affect it.
  if (end < 12 || pulses[end].tick - pulses[end - 12].tick < 6000) return false;
  for (const period of [1, 2, 3, 4]) {
    let identical = true;
    for (let i = end; i > end - 12 + period; i--) {
      const other = i - period;
      if (pulses[i].held !== pulses[other].held ||
          pulses[i].tick - pulses[i - 1].tick !== pulses[other].tick - pulses[other - 1].tick) {
        identical = false;
        break;
      }
    }
    if (identical) return true;
  }
  return false;
}

export function reviewReason(replay: Replay, elapsedMs: number): string | null {
  // Elapsed time comes exclusively from D1 at issuance and receipt. Leave
  // headroom for second resolution timestamps and the player's catch-up ticks.
  if (replay.ticks > elapsedMs * 1.1 + 3000) return 'accelerated_clock';
  const down = new Map<string, number>();
  const history = new Map<string, Pulse[]>();
  let playedField = false;
  let launcherOnly = false;
  const launches: number[] = [];
  for (const [tick, key, value] of replay.events) {
    if (key === 'reset') {
      down.clear();
      continue;
    }
    if (value === true && key !== 'Space' && (switches.has(key) || key.startsWith('Arrow'))) {
      playedField = true;
    }
    if (!switches.has(key)) continue;
    if (value === true) {
      if (!down.has(key)) down.set(key, tick);
      continue;
    }
    const start = down.get(key);
    down.delete(key);
    if (start === undefined || start === tick) continue;
    // Waiting for the physical stop introduces frame-dependent jitter. Look for
    // sustained cycling independently of exact timing, only on launcher-only runs.
    if (key === 'Space' && tick - start >= 80) {
      if (start - (launches.at(-1) ?? start) > 4000) launches.length = 0;
      launches.push(start);
      if (launches.length > 24) launches.shift();
      if (launches.length === 24 && start - launches[0] >= 15000) launcherOnly = true;
    }
    const pulses = history.get(key) ?? [];
    pulses.push({ tick: start, held: tick - start });
    if (pulses.length > 13) pulses.shift();
    history.set(key, pulses);
    if (repeats(pulses)) return 'repeating_controls';
  }
  return launcherOnly && !playedField ? 'continuous_launcher' : null;
}
