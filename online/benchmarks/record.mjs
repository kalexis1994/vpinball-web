// Produce cold-machine inputs separately, so generation never contributes to
// the measured cost of verification. These automated games stay local.
import { readFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { playRanked } from '../tests/play-ranked.mjs';
import { validReplay } from '../src/replays/inputs.ts';

const [, , file, directory, optionsJson = '{}'] = process.argv;
const name = basename(file);
// WPC-95 needs time for its cold diagnostics before accepting cabinet inputs.
const defaults = /^(Attack from Mars |Medieval Madness )/.test(name)
  ? { seed: 1, coins: [16048, 18048, 20048], start: 21848, interval: 1950, hold: 900, ticks: 185000 }
  : {};
const { seed = 123456, ...options } = { ...defaults, ...JSON.parse(optionsJson) };
const bytes = readFileSync(file);
const table = bytes.subarray(-32).toString('hex');
const game = playRanked(bytes, seed, !name.startsWith('Terminator 2'), options);
if (!game?.score || !validReplay(game.replay) || game.outcome !== 'finished') {
  console.error('No complete recording:', name, game?.outcome);
  process.exitCode = 1;
} else {
  mkdirSync(directory, { recursive: true });
  writeFileSync(join(directory, table + '.json'), JSON.stringify({ table, seed, game, options }));
  console.log(name, game.score, game.durationMs, game.replay.ticks);
}
