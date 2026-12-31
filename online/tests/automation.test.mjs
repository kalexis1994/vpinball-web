import test from 'node:test';
import assert from 'node:assert/strict';
import { reviewReason } from '../src/replays/automation.ts';
import { validReplay } from '../src/replays/inputs.ts';

const start = [[500, 'Digit1', true], [700, 'Digit1', false]];

function game(periods, holds, cycles = 24) {
  let tick = 5000;
  const events = [...start];
  for (let i = 0; i < cycles; i++) {
    events.push([tick, 'KeyZ', true], [tick + holds[i % holds.length], 'KeyZ', false]);
    tick += periods[i % periods.length];
  }
  return { ticks: tick, events };
}

test('clock screening tolerates jitter and pauses but identifies accelerated simulation', () => {
  const replay = { ticks: 70000, events: start };
  assert.equal(reviewReason(replay, 66000), null);
  assert.equal(reviewReason(replay, 99000), null);
  assert.equal(reviewReason(replay, 11000), 'accelerated_clock');
});

test('long repeated press and release sequences are held for review', () => {
  for (const replay of [game([1000], [160]), game([1100, 930, 760], [80, 100, 140])]) {
    assert.ok(validReplay(replay));
    assert.equal(reviewReason(replay, replay.ticks), 'repeating_controls');
  }
});

test('brief patterns, varying holds, simultaneous shots and touch moves are allowed', () => {
  const touches = Array.from({ length: 800 }, (_, tick) => [1000 + tick * 10, 'pull', tick / 800]);
  for (const replay of [
    game([900], [50], 7),
    game([760], [80, 96, 64, 112, 160, 64, 96]),
    game([210], [100]),
    { ticks: 12000, events: [...start, [900, 'KeyZ', true], [900, 'KeyM', true], ...touches,
      [9000, 'release', null], [9400, 'reset', null]] },
  ]) {
    assert.ok(validReplay(replay));
    assert.equal(reviewReason(replay, replay.ticks), null);
  }
});

test('unsupported controls and invalid analog values cannot enter the queue', () => {
  for (const event of [[800, 'Debug', true], [800, 'pull', 1.01], [800, 'release', false],
    [1000, 'KeyM', false], [100, 'Space', true]]) {
    assert.equal(validReplay({ ticks: 1000, events: [...start, event] }), false);
  }
});

test('continuous launcher-only cycling survives frame jitter without flagging ordinary launches', () => {
  const cycle = count => {
    const replay = game([830, 940, 1120, 1150, 1270], [370, 340, 420, 310, 325], count);
    replay.events = replay.events.map(([tick, key, value]) => [tick, key === 'KeyZ' ? 'Space' : key, value]);
    return replay;
  };
  const normal = cycle(6);
  assert.equal(reviewReason(normal, normal.ticks), null);
  const repeated = cycle(36);
  assert.equal(reviewReason(repeated, repeated.ticks), 'continuous_launcher');
  repeated.events.push([repeated.ticks - 100, 'KeyM', true], [repeated.ticks - 1, 'KeyM', false]);
  assert.equal(reviewReason(repeated, repeated.ticks), null);
});
