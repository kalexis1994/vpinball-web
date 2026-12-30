export const legacyFormats = new Map([
  ['wmv', 'asf'], ['asf', 'asf'], ['avi', 'avi'], ['mpg', 'mpeg'], ['mpeg', 'mpeg'],
]);

// One converter per sequential import. Release its WASM heap before parsing the VPX.
export class LegacyVideo {
  private worker = new Worker(new URL('./legacyVideo.worker.ts', import.meta.url), { type: 'module' });

  convert(bytes: Uint8Array, format: string): Promise<Uint8Array> {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('Video conversion timed out')), 120_000);
      this.worker.onerror = event => {
        clearTimeout(timer);
        reject(new Error(event.message || 'Video converter failed to load'));
      };
      this.worker.onmessage = ({ data }) => {
        clearTimeout(timer);
        if (data.error) reject(new Error(data.error));
        else resolve(data.result);
      };
      this.worker.postMessage({ bytes, format }, [bytes.buffer]);
    });
  }

  close() { this.worker.terminate(); }
}
