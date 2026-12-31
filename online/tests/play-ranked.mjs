import { readFileSync, readdirSync } from 'node:fs';
import { initSync, addScriptLibrary, verifyRankedGame } from '../../web/src/wasm/vpw_player.js';

// Drive a cold machine with cabinet inputs only. The simulated ROM decides
// the result, game length and final tick. No table data is stored in the test.
export function playRanked(bytes, seed, mechanicalPlunger = false) {
  const scripts = new URL('../../web/src/scripts/', import.meta.url);
  const module = readFileSync(new URL('../../web/src/wasm/vpw_player_bg.wasm', import.meta.url));
  initSync({ module });
  for (const name of readdirSync(scripts).filter(n => n.endsWith('.vbs')).sort()) {
    addScriptLibrary(name, readFileSync(new URL(name, scripts), 'utf8'));
  }
  const events = [];
  const press = (tick, key, duration) => {
    events.push([tick, key, true], [tick + duration, key, false]);
  };
  for (const tick of [2048, 3848, 5648, 10048]) press(tick, 'Digit5', 160);
  press(11848, 'Digit1', 350);
  for (let tick = 13748; tick < 179000; tick += 1850) {
    press(tick, 'Space', mechanicalPlunger ? 900 : 150);
  }
  const debug = console.debug;
  try {
    console.debug = () => {};
    return JSON.parse(verifyRankedGame(bytes, seed, JSON.stringify({ ticks: 180000, events })));
  } finally {
    console.debug = debug;
  }
}
