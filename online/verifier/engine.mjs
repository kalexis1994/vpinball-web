import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { Worker } from 'node:worker_threads';

export function loadEngine() {
  const directory = new URL('../../web/src/scripts/', import.meta.url);
  const scripts = readdirSync(directory).filter(name => name.endsWith('.vbs')).sort()
    .map(name => [name, readFileSync(new URL(name, directory), 'utf8')]);
  const wasm = readFileSync(new URL('../../web/src/wasm/vpw_player_bg.wasm', import.meta.url));
  const rules = createHash('sha256').update(wasm).update(JSON.stringify(scripts)).digest('hex');
  let compiled;
  return { rules, scripts, compile: () => compiled ??= WebAssembly.compile(wasm) };
}

export async function runReplay(engine, data, timeoutMs = 300_000) {
  const module = await engine.compile();
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL('./runner.mjs', import.meta.url), {
      workerData: { ...data, module, scripts: engine.scripts },
      transferList: data.bytes ? [data.bytes.buffer] : [],
      env: {}, stdout: true, stderr: true, execArgv: [],
    });
    worker.stdout.resume();
    worker.stderr.resume();
    let result;
    let error;
    const timeout = setTimeout(() => {
      error = new Error('Replay exceeded its execution budget');
      void worker.terminate();
    }, timeoutMs);
    worker.once('message', game => { result = game; });
    worker.once('error', cause => { error = cause; });
    // Release the concurrency slot only after the WASM instance is gone.
    worker.once('exit', code => {
      clearTimeout(timeout);
      if (error || code || result === undefined) reject(error ?? new Error('Verifier stopped without a result'));
      else resolve(result);
    });
  });
}
