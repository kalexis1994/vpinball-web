// Browser codecs decode local blobs only. FullDMD layout and triggers belong to the engine.
import { listZip, readZipEntry, type ZipEntry } from '../lib/archive';
import { getHost, type PlayerHost } from '../lib/host';
import { readPackSelection, type StoredPack } from '../lib/library';
import { configFiles, packFiles } from '../lib/pinUpPack';
import { audio, type Engine } from '../lib/audio';
import { PinUpImages } from './pinUpImages';

type Clip = { generation: number; path: string; loop: boolean; volume: number; lengthMs: number };

export class PinUpDecoder {
  private channels: PinUpDecoder[] = [];
  private channel?: ReturnType<Engine['connectMedia']>;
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
  private still = false;

  private constructor(private host: PlayerHost, private archive: Blob, private files: Map<string, ZipEntry>,
    private screen = 1) {
    this.video.playsInline = true;
    this.images = new PinUpImages(host, archive, files);
  }

  static async open(linked?: StoredPack, scoped = false) {
    const host = await getHost();
    const key = await host.call<string>('pinUpPack');
    if (!key) return;
    const pack = linked ?? (scoped ? undefined : await readPackSelection(key));
    if (!pack) return;
    const { archive, root, layout } = pack;
    const files = packFiles(await listZip(archive), root, layout);
    const config = await Promise.all(configFiles.map(async name => {
      const file = files.get(name);
      if (!file || file.size > 2_000_000) throw new Error('Invalid PinUp configuration ' + name);
      return new TextDecoder().decode(await readZipEntry(archive, file));
    }));
    const option = layout.slice(root.length + 1);
    const displays = files.get(option + '/displays.pup') ?? files.get('displays.pup');
    const overlays = displays && displays.size <= 2_000_000
      ? new TextDecoder().decode(await readZipEntry(archive, displays)) : '';
    await host.call('pinUpConfigure', [...config, overlays, option]);
    const decoder = new PinUpDecoder(host, archive, files);
    const screens: number[] = JSON.parse(await host.call<string>('pinUpScreens'));
    decoder.channels = screens.map(screen => new PinUpDecoder(host, archive, files, screen));
    return decoder;
  }

  audioGesture() {
    this.channels.forEach(c => c.audioGesture());
    if (!this.live || !this.url || !this.channel || this.closed) return;
    if (this.video.muted) this.video.muted = false;
    if (this.video.paused && !this.video.ended) void this.play();
  }

  visibility(live: boolean) {
    this.channels.forEach(c => c.visibility(live));
    if (live === this.live || this.closed) return;
    this.live = live;
    if (!live) {
      this.video.pause();
      this.images.update([]);
    }
    else {
      if (this.url) void this.play();
      // Pause menus release HUD images. A still has no next video callback.
      if (this.still && this.clip) void this.upload(this.clip);
      if (this.timer === undefined) void this.poll();
    }
  }

  private async play() {
    const clip = this.clip;
    try { await this.video.play(); }
    catch (error) {
      if (!this.live || this.closed || this.clip !== clip) return;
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
        this.host.call<string>('pinUpClip', [this.screen]),
        this.screen === 1 ? this.host.call<string>('pinUpImages') : '[]',
      ]);
      if (this.closed || !this.live) return;
      this.images.update(JSON.parse(images));
      const next: Clip | null = JSON.parse(video);
      if (this.clip?.generation !== next?.generation) {
        this.reset();
        if (next) await this.load(next);
      }
      if (!this.clip || !this.live || !this.url) return;
      if (next) this.channel?.setVolume(next.volume);
      if (this.video.error) throw new Error('Unsupported PinUp video ' + this.clip.path);
      if (this.video.ended ||
          (this.clip.lengthMs > 0 && this.video.currentTime * 1000 >= this.clip.lengthMs)) {
        await this.host.call('pinUpFinished', [this.clip.generation, this.screen]);
        this.reset();
      }
    } catch (error) {
      console.warn('PinUp playback unavailable', error);
      if (this.clip && !this.closed) await this.host.call('pinUpFinished', [this.clip.generation, this.screen]);
      this.reset();
    } finally {
      this.timer = this.live && !this.closed ? window.setTimeout(() => void this.poll(), 65) : undefined;
    }
  }

  private async load(clip: Clip) {
    this.clip = clip;
    const path = clip.path.replaceAll('\\', '/');
    const entry = path.endsWith('/') ? [...this.files.entries()].find(([name]) =>
      name.startsWith(path) && /\.(mp4|m4v|mov|webm|ogv)$/i.test(name))?.[1] : this.files.get(path);
    if (!entry || !/\.(mp4|m4v|mov|webm|ogv|png|jpe?g)$/i.test(entry.name) || entry.size > 256 * 1024 * 1024)
      throw new Error('Missing or unsupported PinUp video ' + path);
    const bytes = await readZipEntry(this.archive, entry);
    if (this.closed) return;
    const blob = new Blob([bytes as BlobPart]);
    if (/\.(png|jpe?g)$/i.test(entry.name)) {
      const image = await createImageBitmap(blob);
      this.context.clearRect(0, 0, 480, 270);
      this.context.drawImage(image, 0, 0, 480, 270);
      image.close();
      this.still = true;
      if (!this.closed && this.live) await this.upload(clip);
      return;
    }
    if (!this.channel) {
      try {
        const engine = await audio();
        if (this.closed) return;
        this.channel = engine.connectMedia(this.video);
      } catch (error) { console.warn('PinUp audio unavailable', error); }
    }
    this.url = URL.createObjectURL(blob);
    this.video.loop = clip.loop;
    this.channel?.setVolume(clip.volume);
    this.video.muted = !this.channel;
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
      this.uploading = true;
      void this.upload(clip)
        .finally(() => { this.uploading = false; });
    });
  }

  private upload(clip: Clip) {
    const { buffer } = this.context.getImageData(0, 0, 480, 270).data;
    return this.host.call('pinUpFrame', [clip.generation, new Uint8Array(buffer), this.screen, this.still], [buffer]);
  }

  private reset() {
    this.still = false;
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
    this.channels.forEach(c => c.close());
    this.closed = true;
    this.channel?.close();
    this.images.update([]);
    window.clearTimeout(this.timer);
    this.reset();
  }
}
