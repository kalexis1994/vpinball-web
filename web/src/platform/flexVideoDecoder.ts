import { getHost, type PlayerHost } from '../lib/host';

type Playback = { id: number; seconds: number; loop: boolean; rate: number };

// FlexDMD uses the picture track only. Never insert the decoder into the UI.
class VideoStream {
  private video = document.createElement('video');
  private canvas = new OffscreenCanvas(1, 1);
  private context = this.canvas.getContext('2d', { willReadFrequently: true })!;
  private busy = false;
  private closed = false;
  private ready = false;
  private url?: string;
  private desired?: Playback;

  constructor(private host: PlayerHost, private id: number) {
    const video = this.video;
    video.muted = true;
    video.playsInline = true;
    video.onerror = () => {
      if (!this.closed) console.warn('FlexDMD video codec unavailable', video.error?.message);
    };
    video.onloadeddata = () => {
      if (this.closed || !video.videoWidth || !video.videoHeight) return;
      const scale = Math.min(1, 512 / Math.max(video.videoWidth, video.videoHeight));
      this.canvas.width = Math.max(1, Math.round(video.videoWidth * scale));
      this.canvas.height = Math.max(1, Math.round(video.videoHeight * scale));
      this.ready = true;
      this.capture();
      if (this.desired) this.sync(this.desired);
    };
    video.onseeked = () => this.capture();
    void host.call<Uint8Array>('flexVideoBytes', [id]).then(bytes => {
      if (!bytes.length || this.closed) return;
      this.url = URL.createObjectURL(new Blob([bytes as BlobPart]));
      video.src = this.url;
      const next = () => {
        if (this.closed) return;
        this.capture();
        video.requestVideoFrameCallback(next);
      };
      video.requestVideoFrameCallback(next);
    }).catch(error => console.warn('FlexDMD media unavailable', error));
  }

  sync(request: Playback) {
    this.desired = request;
    if (!this.ready || this.closed) return;
    const video = this.video;
    video.loop = request.loop;
    const target = request.loop ? request.seconds % video.duration : Math.min(request.seconds, video.duration);
    if (!video.seeking && Math.abs(video.currentTime - target) > (request.rate ? 0.12 : 0.002))
      video.currentTime = target;
    if (!request.rate || (!request.loop && target >= video.duration)) {
      video.pause();
    } else {
      video.playbackRate = Math.max(0.0625, request.rate);
      if (video.paused) void video.play().catch(() => {});
    }
  }

  private capture() {
    if (!this.ready || this.closed || this.busy || this.video.readyState < 2) return;
    const { width, height } = this.canvas;
    this.context.drawImage(this.video, 0, 0, width, height);
    const { buffer } = this.context.getImageData(0, 0, width, height).data;
    this.busy = true;
    void this.host.call('flexVideoFrame', [this.id, width, height, this.video.duration, new Uint8Array(buffer)], [buffer])
      .catch(error => { if (!this.closed) console.warn('FlexDMD frame unavailable', error); })
      .finally(() => { this.busy = false; });
  }

  close() {
    this.closed = true;
    this.video.pause();
    this.video.removeAttribute('src');
    this.video.load();
    if (this.url) URL.revokeObjectURL(this.url);
  }
}

export class FlexVideoDecoder {
  private streams = new Map<number, VideoStream>();
  private timer?: number;
  private polling = false;

  private constructor(private host: PlayerHost) {}

  static async open() {
    const host = await getHost();
    if (await host.call<boolean>('hasFlexVideos')) return new FlexVideoDecoder(host);
  }

  visibility(live: boolean) {
    if (!live) return this.close();
    if (this.timer === undefined) this.timer = window.setInterval(() => void this.poll(), 50);
  }

  private async poll() {
    if (this.polling) return;
    this.polling = true;
    try {
      const requests: Playback[] = JSON.parse(await this.host.call<string>('flexVideoRequests'));
      if (this.timer === undefined) return;
      for (const [id, stream] of this.streams) {
        if (!requests.some(r => r.id === id)) {
          stream.close();
          this.streams.delete(id);
        }
      }
      for (const request of requests) {
        let stream = this.streams.get(request.id);
        if (!stream) {
          stream = new VideoStream(this.host, request.id);
          this.streams.set(request.id, stream);
        }
        stream.sync(request);
      }
    } catch (error) {
      console.warn('FlexDMD playback unavailable', error);
      this.close();
    } finally { this.polling = false; }
  }

  close() {
    window.clearInterval(this.timer);
    this.timer = undefined;
    for (const stream of this.streams.values()) stream.close();
    this.streams.clear();
  }
}
