import type { ExportRequest } from './protocol';
import { exportBundle, type TransferOptions } from './transfer';

const MiB = 1024 * 1024;
const memoryFallbackLimit = 16 * MiB;

// Leave room for incompressible Zstandard blocks, small frame headers and the index.
export function outputBudget(request: ExportRequest) {
  const bytes = request.originalBytes ?? request.sources.reduce((sum, file) => sum + file.blob.size, 0);
  return Math.ceil(bytes * 1.01) + 1024 * request.sources.length + MiB + 44;
}

/** A picker handle must be obtained during the user's save gesture. */
export async function writeBundleFile(request: ExportRequest, file: FileSystemFileHandle, options?: TransferOptions) {
  options?.signal?.throwIfAborted();
  const output = await file.createWritable();
  return exportBundle(request, output, options);
}

export function temporaryStorage(budget: number, availableBytes?: number) {
  if (availableBytes !== undefined && availableBytes >= budget) return 'disk';
  if (budget <= memoryFallbackLimit) return 'memory';
  throw new Error('Insufficient temporary storage for this bundle. Choose a writable file or free space.');
}

/** The consumer must finish copying the file before resolving. OPFS snapshots
 * become invalid when the backing file is removed. */
export async function withTemporaryBundle(
  request: ExportRequest,
  consume: (blob: Blob) => Promise<void>,
  options: TransferOptions = {},
) {
  options.signal?.throwIfAborted();
  const budget = outputBudget(request);
  let root: FileSystemDirectoryHandle | undefined;
  let availableBytes: number | undefined;
  try {
    if (typeof FileSystemFileHandle === 'undefined'
        || !FileSystemFileHandle.prototype.createWritable) {
      throw new Error('Writable files unavailable');
    }
    const estimate = await navigator.storage.estimate();
    root = await navigator.storage.getDirectory();
    availableBytes = (estimate.quota ?? 0) - (estimate.usage ?? 0);
  } catch {
    // Private browsing and insecure contexts may omit storage APIs.
  }
  if (temporaryStorage(budget, availableBytes) === 'memory' || !root) {
    const chunks: Uint8Array<ArrayBuffer>[] = [];
    const result = await exportBundle(request, new WritableStream({
      write(bytes) { chunks.push(bytes); },
    }), options);
    options.signal?.throwIfAborted();
    await consume(new Blob(chunks, { type: 'application/octet-stream' }));
    return { ...result, temporaryBytes: 0 };
  }

  options.signal?.throwIfAborted();
  const name = 'bundle-' + crypto.randomUUID() + '.tmp';
  const file = await root.getFileHandle(name, { create: true });
  try {
    const result = await writeBundleFile(request, file, options);
    options.signal?.throwIfAborted();
    const blob = await file.getFile();
    await consume(blob);
    return { ...result, temporaryBytes: blob.size };
  } finally {
    await root.removeEntry(name);
  }
}
