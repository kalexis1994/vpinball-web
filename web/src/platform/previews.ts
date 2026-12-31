import { cachedPreview, cachePreview, readThumbnail } from '../lib/library';
import { getHost } from '../lib/host';
import type { TableEntry } from '../lib/types';

type Request = { entry: TableEntry; signal: AbortSignal };

async function upload({entry, signal}: Request, bytes: ArrayBuffer) {
  const host = await getHost();
  if (!signal.aborted) await host.call('interfaceThumbnail', [entry.id, new Uint8Array(bytes)], [bytes]);
}

/** Load cached photos immediately. Decode at most one large table at a time
 * and release the worker's WASM heap before launching a game. */
export class PreviewQueue {
  private waiting: Request[] = [];
  private active?: Request;
  private worker?: Worker;

  request(entry: TableEntry, signal: AbortSignal, render: boolean) {
    const request = { entry, signal };
    const source = render ? cachedPreview(entry.id) : readThumbnail(entry);
    void source.catch(() => null).then(async bytes => {
      if (signal.aborted) return;
      if (bytes) return upload(request, bytes);
      if (!render) return;
      const host = await getHost();
      if (signal.aborted) return;
      await host.call('interfacePreviewPending', [entry.id]);
      if (signal.aborted) return;
      this.waiting.push(request);
      this.pump();
    }).catch(error => console.warn('Preview unavailable', error));
  }

  prune() {
    this.waiting = this.waiting.filter(r => !r.signal.aborted);
    if (this.active?.signal.aborted) {
      this.stop();
      this.pump();
    }
  }

  private stop() {
    this.worker?.terminate();
    this.worker = undefined;
    this.active = undefined;
  }

  private pump() {
    if (this.active) return;
    const request = this.waiting.shift();
    if (!request) return this.stop();
    this.active = request;
    try {
      this.worker ??= new Worker(new URL('../lib/preview.worker.ts', import.meta.url), { type: 'module' });
      this.worker.onmessage = ({data}) => void this.finish(request, data.bytes, data.error);
      this.worker.onerror = event => {
        event.preventDefault();
        void this.finish(request, undefined, event.message);
      };
      this.worker.postMessage(request.entry.id);
    } catch (error) {
      void this.finish(request, undefined, String(error));
    }
  }

  private async finish(request: Request, bytes?: ArrayBuffer, error?: string) {
    if (request !== this.active) return;
    try {
      if (bytes) {
        void cachePreview(request.entry.id, bytes).catch(e => console.warn('Preview cache unavailable', e));
        await upload(request, bytes);
      } else {
        this.worker?.terminate();
        this.worker = undefined;
        console.warn('Could not generate table preview', error);
        const fallback = await readThumbnail(request.entry).catch(() => null);
        // Empty bytes end the pending state and leave the procedural poster.
        await upload(request, fallback ?? new ArrayBuffer(0));
      }
    } catch (reason) {
      console.warn('Preview unavailable', reason);
    } finally {
      if (request === this.active) {
        this.active = undefined;
        this.pump();
      }
    }
  }
}
