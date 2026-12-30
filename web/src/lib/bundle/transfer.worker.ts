/// <reference lib="webworker" />
import init, { BundleJob } from '../../wasm/vpw_bundle_web.js';
import wasmUrl from '../../wasm/vpw_bundle_web_bg.wasm?url';
import type { BundleRequest, BundleResponse } from './protocol';

let job: BundleJob | undefined;
let memory: WebAssembly.Memory;

self.onmessage = async ({ data }: MessageEvent<BundleRequest | 'next'>) => {
  try {
    if (data !== 'next') {
      memory = (await init({ module_or_path: wasmUrl })).memory;
      job = data.kind === 'export'
        ? BundleJob.startExport(data.sources.map(file => file.path), data.sources.map(file => file.blob), data.romSet)
        : BundleJob.openBundle(data.blob, data.entry);
    }
    if (!job) throw new Error('Bundle transfer is not active');
    const bytes = job.pull() as Uint8Array<ArrayBuffer> | undefined;
    const readBytes = job.readBytes();
    if (bytes) {
      self.postMessage({ kind: 'chunk', bytes, readBytes } satisfies BundleResponse, [bytes.buffer]);
    } else {
      const index = JSON.parse(job.index()!);
      const footer = job.footer() as Uint8Array<ArrayBuffer> | undefined;
      job.free();
      job = undefined;
      self.postMessage({ kind: 'done', index, footer, readBytes, wasmBytes: memory.buffer.byteLength } satisfies BundleResponse);
    }
  } catch (error) {
    self.postMessage({ kind: 'error', message: error instanceof Error ? error.message : String(error) } satisfies BundleResponse);
  }
};
