import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';

// Combine repeated local measurements of the same recordings and engine.
const reports = process.argv.slice(2).map(file => JSON.parse(readFileSync(file, 'utf8')));
if (!reports.length) throw new Error('Pass one or more measurement reports');
const configuration = ({ rules, rates, memory, regions, storage, platform, node }) =>
  ({ rules, rates, memory, regions, storage, platform, node });
const groups = new Map();
for (const report of reports) {
  assert.deepEqual(configuration(report), configuration(reports[0]), 'Incompatible engine or pricing');
  const { results } = report;
  for (const row of results) {
    const group = groups.get(row.table) ?? [];
    if (group.length) {
      for (const field of ['score', 'ticks', 'durationMs', 'bytes', 'title']) {
        assert.equal(row[field], group[0][field], 'Incompatible game for ' + row.title);
      }
    }
    group.push(row);
    groups.set(row.table, group);
  }
}

function median(values) {
  values.sort((a, b) => a - b);
  return (values[Math.floor(values.length / 2)] + values[Math.floor((values.length - 1) / 2)]) / 2;
}

console.log('Edition,Runs,Score,Game duration ms,Bundle bytes,Median CPU ms,Median elapsed ms,Max peak RSS MiB,Median estimated USD,Estimated USD per 1000');
for (const rows of groups.values()) {
  const { title, score, durationMs, bytes } = rows[0];
  const cost = median(rows.map(r => r.estimatedUsd));
  const label = title.replace(/^[=+@-]/, "'$&").replaceAll('"', '""');
  console.log([`"${label}"`, rows.length, score, durationMs, bytes, median(rows.map(r => r.cpuMs)),
    median(rows.map(r => r.wallMs)), Math.max(...rows.map(r => r.peakMiB)),
    cost.toFixed(9), (1000 * cost).toFixed(6)].join(','));
}
