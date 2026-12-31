// Each replay gets a fresh WASM instance. Never resolve a path supplied by a player.
import { readFileSync } from 'node:fs';
import { parentPort, workerData } from 'node:worker_threads';
import { initSync, addScriptLibrary, verifyRankedGame } from '../../web/src/wasm/vpw_player.js';

const { module, scripts, file, table, seed, replay } = workerData;
// Avoid streaming every timer and script call back to the parent thread.
console.debug = () => {};
initSync({ module });
for (const [name, text] of scripts) addScriptLibrary(name, text);
const bytes = workerData.bytes ? Buffer.from(workerData.bytes.buffer) : readFileSync(file);
if (bytes.subarray(-32).toString('hex') !== table) throw new Error('Verifier bundle changed');
const result = verifyRankedGame(bytes, seed, JSON.stringify(replay));
const game = JSON.parse(result);
// The first confirmed game-over is the only valid end of a recording.
if (game?.replay?.ticks !== replay.ticks) parentPort.postMessage(null);
else parentPort.postMessage({ score: game.score, outcome: game.outcome, durationMs: game.durationMs });
