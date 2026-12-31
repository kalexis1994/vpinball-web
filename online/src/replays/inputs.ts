export type Input = [number, string, boolean | number | null];
export type Replay = { ticks: number; events: Input[] };

const controls = new Set(['Digit1', 'Digit5', 'KeyZ', 'KeyM', 'Space', 'ArrowLeft', 'ArrowRight',
  'ArrowUp', 'ShiftLeft', 'ShiftRight']);

export function validReplay(data: unknown): data is Replay {
  const { ticks, events } = (data ?? {}) as Record<string, unknown>;
  if (typeof ticks !== 'number' || !Number.isInteger(ticks) || ticks < 1 || ticks > 900_000 ||
      !Array.isArray(events) || !events.length || events.length > 8192) return false;
  let previous = 0;
  let started = false;
  for (const event of events) {
    if (!Array.isArray(event) || event.length !== 3) return false;
    const [tick, key, value] = event;
    if (!Number.isInteger(tick) || tick < previous || tick >= ticks) return false;
    previous = tick;
    if (key === 'pull') {
      if (typeof value !== 'number' || !(value >= 0 && value <= 1)) return false;
    } else if (key === 'release' || key === 'reset') {
      if (value !== null) return false;
    } else if (!controls.has(key) || typeof value !== 'boolean') return false;
    if (key === 'Digit1' && value === true) started = true;
  }
  return started;
}
