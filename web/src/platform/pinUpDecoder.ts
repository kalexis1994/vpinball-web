// Browser codecs decode local blobs only. FullDMD layout and triggers belong to the engine.
import { listZip, readZipEntry, type ZipEntry } from '../lib/archive';
import { getHost, type PlayerHost } from '../lib/host';
import { readPack } from '../lib/library';
import { settings } from '../lib/settings';
import { PinUpImages } from './pinUpImages';

type Clip = { generation: number; path: string; loop: boolean; volume: number; lengthMs: number };

export class PinUpDecoder {
  private images: PinUpImages;
  private video = document.createElement('video');
  private canvas = new OffscreenCanvas(480, 270);
  private context = this.canvas.getContext('2d', { willReadFrequently: true })!;
  private clip?: Clip;
  private live = false;
  private closed = false;
  private timer?: number;
  private lastTime = -1;
  private url?: string;
  private uploading = false;

  private constructor(private host: PlayerHost, private archive: Blob, private files: Map<string, ZipEntry>) {
    this.video.playsInline = true;
    this.images = new PinUpImages(host, archive, files);
  }

  static async open() {
    const host = await getHost();
    const key = await host.call<string>('pinUpPack');
    if (!key) return;
    const archive = await readPack(key);
    if (!archive) return;
    const files = new Map<string, ZipEntry>();
    for (const entry of await listZip(archive)) {
      const path = entry.path.toLowerCase();
      if (path.startsWith(key + '/')) files.set(path.slice(key.length + 1), entry);
    }
    const rules = files.get('triggers.pup');
    if (!rules || rules.size > 2_000_000) return;
    const csv = new TextDecoder().decode(await readZipEntry(archive, rules));
    await host.call('pinUpConfigure', [csv]);
    return new PinUpDecoder(host, archive, files);
  }

  visibility(live: boolean) {
    if (live === this.live || this.closed) return;
    this.live = live;
    if (!live) {
      this.video.pause();
      this.images.update([]);
    }
    else {
      if (this.url) void this.play();
      if (this.timer === undefined) void this.poll();
    }
  }

  private async play() {
    try { await this.video.play(); }
    catch (error) {
      if (error instanceof DOMException && error.name === 'NotAllowedError') {
        this.video.muted = true;
        await this.video.play().catch(() => {});
      }
    }
  }

  private async poll() {
    this.timer = -1;
    try {
      if (!this.live || this.closed) return;
      const [video, images] = await Promise.all([
        this.host.call<string>('pinUpClip'), this.host.call<string>('pinUpImages'),
      ]);
      if (this.closed || !this.live) return;
      this.images.update(JSON.parse(images));
      const next: Clip | null = JSON.parse(video);
      if (this.clip?.generation !== next?.generation) {
        this.reset();
        if (next) await this.load(next);
      }
      if (!this.clip || !this.live) return;
      const mix = settings();
      this.video.volume = Math.min(1, this.clip.volume * mix.volume * mix.volumeTable / 100);
      if (this.video.ended || this.video.error ||
          (this.clip.lengthMs > 0 && this.video.currentTime * 1000 >= this.clip.lengthMs)) {
        await this.host.call('pinUpFinished', [this.clip.generation]);
        this.reset();
      }
    } catch (error) {
      console.warn('PinUp playback unavailable', error);
      if (this.clip && !this.closed) await this.host.call('pinUpFinished', [this.clip.generation]);
      this.reset();
    } finally {
      this.timer = this.live && !this.closed ? window.setTimeout(() => void this.poll(), 65) : undefined;
    }
  }

  private async load(clip: Clip) {
    this.clip = clip;
    const path = clip.path.replaceAll('\\', '/');
    const entry = path.endsWith('/') ? [...this.files.values()].find(e =>
      e.path.toLowerCase().includes('/' + path) && /\.mp4$/i.test(e.name)) : this.files.get(path);
    if (!entry || !/\.mp4$/i.test(entry.name) || entry.size > 256 * 1024 * 1024)
      throw new Error('Missing or unsupported PinUp video ' + path);
    const bytes = await readZipEntry(this.archive, entry);
    if (this.closed) return;
    this.url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: 'video/mp4' }));
    this.video.loop = clip.loop;
    this.video.volume = 0;
    this.video.muted = false;
    this.video.src = this.url;
    if (this.live) void this.play();
    this.capture(clip);
  }

  private capture(clip: Clip) {
    this.video.requestVideoFrameCallback((_, frame) => {
      if (this.clip !== clip || this.closed) return;
      this.capture(clip);
      if (!this.live || this.uploading || Math.abs(frame.mediaTime - this.lastTime) < 1 / 30 - 0.001) return;
      this.lastTime = frame.mediaTime;
      this.context.drawImage(this.video, 0, 0, 480, 270);
      const { buffer } = this.context.getImageData(0, 0, 480, 270).data;
      this.uploading = true;
      void this.host.call('pinUpFrame', [clip.generation, new Uint8Array(buffer)], [buffer])
        .finally(() => { this.uploading = false; });
    });
  }

  private reset() {
    this.clip = undefined;
    this.lastTime = -1;
    if (!this.url) return;
    this.video.pause();
    this.video.removeAttribute('src');
    this.video.load();
    URL.revokeObjectURL(this.url);
    this.url = undefined;
  }

  close() {
    this.closed = true;
    this.images.update([]);
    window.clearTimeout(this.timer);
    this.reset();
  }
}
