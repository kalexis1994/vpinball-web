import CabinetWorker from './cabinet.worker?worker';
import type { CabinetResult } from './cabinet.worker';
import type { TableEntry } from '../types';
import { readLibraryBlob } from '../library';
import { playbackBlob } from './import';

// Limit the second WASM heap to one transaction. The only input the worker
// can request is another reviewed edition in this local library.
export async function cabinetSources(edition: string, tables: TableEntry[]): Promise<CabinetResult> {
  const worker = new CabinetWorker();
  try {
    return await new Promise<CabinetResult>((resolve, reject) => {
      worker.onerror = event => reject(new Error(event.message || 'Cabinet worker failed'));
      worker.onmessageerror = () => reject(new Error('Invalid cabinet worker reply'));
      worker.onmessage = async ({ data }: MessageEvent<CabinetResult | { error: string } | { key: string }>) => {
        if ('error' in data) return reject(new Error(data.error));
        if (!('key' in data)) return resolve(data);
        try {
          const donor = tables.find(t => t.reviewedEdition === data.key);
          const blob = donor && await readLibraryBlob(donor.id);
          const source = donor?.bundleId && blob ? await playbackBlob(blob) : blob;
          worker.postMessage({ edition, source });
        } catch (error) { reject(error); }
      };
      worker.postMessage({ edition });
    });
  } finally { worker.terminate(); }
}
