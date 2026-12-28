// Map browser input codes to the stable cabinet codes expected by table scripts.

/** Everything a player can bind. */
export type ActionId =
  | 'leftFlipper'
  | 'rightFlipper'
  | 'plunger'
  | 'nudgeLeft'
  | 'nudgeRight'
  | 'nudgeCenter'
  | 'coin'
  | 'start'
  | 'newBall';

interface Action {
  id: ActionId;
  code: string;
}

export type KeyMap = Record<ActionId, string>;
/** A gamepad button index, or `null` for "not bound to this pad". */
export type PadMap = Record<ActionId, number | null>;

/** The keyboard as the machine itself is labelled. */
export const DEFAULT_KEYS: KeyMap = {
  leftFlipper: 'KeyZ',
  rightFlipper: 'KeyM',
  plunger: 'Space',
  nudgeLeft: 'ArrowLeft',
  nudgeRight: 'ArrowRight',
  nudgeCenter: 'ArrowUp',
  coin: 'Digit5',
  start: 'Digit1',
  newBall: 'Enter',
};

/**
 * The pad, in the standard mapping every browser reports controllers in.
 *
 * The shoulders are the flippers because that is where a cabinet's flipper
 * buttons are — under the fingers, one each side — and everything else falls
 * where a console player expects it.
 */
export const DEFAULT_PAD: PadMap = {
  leftFlipper: 4,
  rightFlipper: 5,
  plunger: 0,
  nudgeLeft: 14,
  nudgeRight: 15,
  nudgeCenter: 12,
  coin: 8,
  start: 9,
  newBall: 3,
};

const ACTIONS = (Object.keys(DEFAULT_KEYS) as ActionId[]).map(id => ({
  id, code: DEFAULT_KEYS[id],
}));

/** Which action a physical key stands for, if any. */
export function actionForKey(keys: KeyMap, code: string): Action | undefined {
  return ACTIONS.find((a) => keys[a.id] === code);
}

/** Which action a pad button stands for, if any. */
export function actionForButton(pad: PadMap, button: number): Action | undefined {
  return ACTIONS.find((a) => pad[a.id] === button);
}

/**
 * A map with anything unrecognised dropped and anything missing filled in.
 *
 * Bindings come out of storage written by an older version of this page, or
 * by nothing at all. What must never happen is a table with no flippers
 * because a key this build does not know sat in the slot.
 */
export function cleanKeys(stored: unknown): KeyMap {
  const out = { ...DEFAULT_KEYS };
  if (stored && typeof stored === 'object') {
    for (const a of ACTIONS) {
      const v = (stored as Record<string, unknown>)[a.id];
      if (typeof v === 'string') out[a.id] = v;
    }
  }
  return out;
}

export function cleanPad(stored: unknown): PadMap {
  const out = { ...DEFAULT_PAD };
  if (stored && typeof stored === 'object') {
    for (const a of ACTIONS) {
      const v = (stored as Record<string, unknown>)[a.id];
      if (v === null) out[a.id] = null;
      else if (typeof v === 'number' && Number.isInteger(v) && v >= 0 && v < 32) {
        out[a.id] = v;
      }
    }
  }
  return out;
}
