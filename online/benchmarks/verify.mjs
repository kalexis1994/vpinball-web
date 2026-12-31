import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { trustedBundles } from '../verifier/catalog.mjs';

const [, , build, recordings, ...files] = process.argv;
const bundles = trustedBundles(files);
const functions = resolve(build, '.vercel/output/functions');
const read = path => JSON.parse(readFileSync(join(functions, 'verify.func', path), 'utf8'));
const { memory, regions } = read('.vc-config.json');
const { rules, tables } = read('manifest.json');
if (regions[0] !== 'iad1') throw new Error('Benchmark rates apply only to iad1');
const rates = { cpuHour: 0.128, gbHour: 0.0106, invocation: 0.0000006 };
const repetitions = Number(process.env.VPW_VERIFIER_RUNS ?? 1);
if (!Number.isSafeInteger(repetitions) || repetitions < 1) throw new Error('Expected a positive run count');
const measure = fileURLToPath(new URL('./measure.mjs', import.meta.url));
const results = [];
for (let run = 1; run <= repetitions; run++) {
  for (const { table, title, size } of tables) {
    const { file } = bundles.get(table);
    const recording = join(recordings, table + '.json');
    const metrics = JSON.parse(execFileSync(process.execPath, [measure, functions, file, recording],
      { encoding: 'utf8', timeout: 370000 }));
    const usd = rates.invocation + (metrics.cpuMs * rates.cpuHour +
      metrics.wallMs * memory / 1024 * rates.gbHour) / 3600000;
    const result = { run, table, title, bytes: size, ...metrics, estimatedUsd: Number(usd.toFixed(9)) };
    console.log(run, title, JSON.stringify(metrics), result.estimatedUsd);
    results.push(result);
  }
}
writeFileSync(join(build, 'measurements.json'), JSON.stringify({
  measuredAt: new Date().toISOString(), node: process.version, platform: process.platform,
  storage: 'Local files streamed through simulated R2 transport', rules, memory, regions, rates, results,
}, null, 2));
