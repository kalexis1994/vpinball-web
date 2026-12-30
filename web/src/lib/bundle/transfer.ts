import TransferWorker from './transfer.worker?worker';
import type { BundleIndex, BundleRequest, BundleResponse, ExportRequest } from './protocol';

export interface TransferOptions {
  signal?: AbortSignal;
  onProgress?: (readBytes: number, writtenBytes: number) => void;
}

export interface TransferResult {
  index: BundleIndex;
  footer?: Uint8Array<ArrayBuffer>;
  readBytes: number;
  writtenBytes: number;
  peakChunkBytes: number;
  wasmBytes: number;
  elapsedMs: number;
}

type Destination = WritableStream<Uint8Array<ArrayBuffer>>;

// Each request owns a worker and a provisional destination. Only a verified EOF
// closes the writer. Abort the destination on cancellation or integrity errors.
async function transfer(request: BundleRequest, output?: Destination, options: TransferOptions = {}) {
  const start = performance.now();
  const writer = output?.getWriter();
  const fileSink = typeof FileSystemWritableFileStream !== 'undefined'
    && output instanceof FileSystemWritableFileStream;
  const { signal } = options;
  let worker: Worker | undefined;
  let writtenBytes = 0;
  let peakChunkBytes = 0;
  let fail: (error: unknown) => void;
  const cancel = () => fail(signal!.reason);
  try {
    signal?.throwIfAborted();
    const done = await new Promise<Extract<BundleResponse, { kind: 'done' }>>((resolve, reject) => {
      fail = reject;
      signal?.addEventListener('abort', cancel, { once: true });
      const current = worker = new TransferWorker();
      current.onerror = event => reject(new Error(event.message || 'Bundle worker failed'));
      current.onmessageerror = () => reject(new Error('Invalid bundle worker message'));
      current.onmessage = async ({ data }: MessageEvent<BundleResponse>) => {
        try {
          if (data.kind === 'error') throw new Error(data.message);
          if (data.kind === 'done') return resolve(data);
          if (!writer) throw new Error('Unexpected bundle payload');
          const size = data.bytes.length;
          peakChunkBytes = Math.max(peakChunkBytes, size);
          if (size) await writer.write(data.bytes);
          // A completed file write releases ownership. Custom streams can retain
          // the view (e.g. the small Blob fallback), so leave those buffers intact.
          if (fileSink && size) {
            const buffer = data.bytes.buffer as ArrayBuffer & { transfer?(size: number): ArrayBuffer };
            buffer.transfer?.(0);
          }
          writtenBytes += size;
          options.onProgress?.(data.readBytes, writtenBytes);
          signal?.throwIfAborted();
          // One acknowledged write at a time, even on slow disks.
          current.postMessage('next');
        } catch (error) {
          reject(error);
        }
      };
      current.postMessage(request);
    });
    signal?.throwIfAborted();
    await writer?.close();
    return {
      index: done.index, footer: done.footer, readBytes: done.readBytes, wasmBytes: done.wasmBytes,
      writtenBytes, peakChunkBytes, elapsedMs: performance.now() - start,
    } satisfies TransferResult;
  } catch (error) {
    worker?.terminate();
    await writer?.abort(error).catch(() => {});
    throw error;
  } finally {
    signal?.removeEventListener('abort', cancel);
    worker?.terminate();
    writer?.releaseLock();
  }
}

export function exportBundle(request: ExportRequest, output: Destination, options?: TransferOptions) {
  return transfer(request, output, options);
}

export function inspectBundle(blob: Blob, signal?: AbortSignal) {
  return transfer({ kind: 'read', blob }, undefined, { signal });
}

export function extractEntry(blob: Blob, entry: number, output: Destination, options?: TransferOptions) {
  if (!Number.isSafeInteger(entry) || entry < 0 || entry >= 512) throw new RangeError('Invalid bundle entry');
  return transfer({ kind: 'read', blob, entry }, output, options);
}
