import { readZipEntry, type ZipEntry } from '../lib/archive';
import type { PlayerHost } from '../lib/host';

type ImageRequest = { path: string; interval: number };

/** Decode only the images requested by the visible FullDMD page, one frame at a time. */
export class PinUpImages {
  private active = new Map<string, AbortController>();

  constructor(private host: PlayerHost, private archive: Blob, private files: Map<string, ZipEntry>) {}

  update(requests: ImageRequest[]) {
    for (const [path, controller] of this.active) {
      if (!requests.some(r => r.path === path)) {
        controller.abort();
        this.active.delete(path);
      }
    }
    for (const request of requests) {
      if (this.active.has(request.path) || this.active.size >= 8) continue;
      const controller = new AbortController();
      this.active.set(request.path, controller);
      void this.decode(request, controller.signal).catch(error => {
        if (!controller.signal.aborted) console.warn('PinUp image unavailable', request.path, error);
      });
    }
  }

  private async decode({ path, interval }: ImageRequest, signal: AbortSignal) {
    const entry = this.files.get(path);
    if (!entry || entry.size > 32 * 1024 * 1024) return;
    const bytes = await readZipEntry(this.archive, entry);
    if (signal.aborted) return;
    const type = path.endsWith('.gif') ? 'image/gif' : path.endsWith('.png') ? 'image/png' : 'image/jpeg';
    const canvas = new OffscreenCanvas(1, 1);
    const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
    const send = async (image: VideoFrame | ImageBitmap, w: number, h: number) => {
      const scale = Math.min(480 / w, 270 / h, 1);
      canvas.width = Math.max(1, Math.round(w * scale));
      canvas.height = Math.max(1, Math.round(h * scale));
      ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
      const { buffer } = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
      if (!signal.aborted) await this.host.call('pinUpImageFrame',
        [path, canvas.width, canvas.height, new Uint8Array(buffer)], [buffer]);
    };
    if (typeof ImageDecoder === 'undefined' || type !== 'image/gif') {
      const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type }));
      try { await send(bitmap, bitmap.width, bitmap.height); } finally { bitmap.close(); }
      return;
    }
    const decoder = new ImageDecoder({ data: bytes as Uint8Array<ArrayBuffer>, type });
    try {
      await decoder.tracks.ready;
      const count = decoder.tracks.selectedTrack?.frameCount ?? 0;
      for (let index = 0; !signal.aborted && count > 0; index = (index + 1) % count) {
        const { image } = await decoder.decode({ frameIndex: index });
        try { await send(image, image.displayWidth, image.displayHeight); } finally { image.close(); }
        if (count === 1) break;
        await new Promise(resolve => setTimeout(resolve, interval));
      }
    } finally { decoder.close(); }
  }
}
