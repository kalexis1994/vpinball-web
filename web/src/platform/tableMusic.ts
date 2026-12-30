import { audio, type Engine } from '../lib/audio';
import { getHost, type PlayerHost } from '../lib/host';

type Track = { generation: number; path: string; volume: number };

// Only imported blobs may be selected. A natural end is distinct from
// EndMusic, a replacement, a pause or an unsupported file.
export class TableMusic {
  private generation = 0;
  private current?: { player: HTMLAudioElement; url: string; channel: ReturnType<Engine['connectMedia']> };
  private live = false;
  private closed = false;

  private constructor(private tracks: Map<string, Blob>, private host: PlayerHost, private engine: Engine) {}

  static async open(tracks?: Map<string, Blob>) {
    if (!tracks?.size) return;
    const files = new Map([...tracks].map(([name, file]) => [name.toLowerCase(), file]));
    return new TableMusic(files, await getHost(), await audio());
  }

  async poll() {
    const track: Track | null = JSON.parse(await this.host.call<string>('musicTrack'));
    if (this.closed || !track || track.generation === this.generation) return;
    this.stop();
    this.generation = track.generation;
    const file = this.tracks.get(track.path.toLowerCase().replace(/^(\.\/)?(music\/)?/, ''));
    if (!file) return;
    const player = new Audio();
    const url = URL.createObjectURL(file);
    const channel = this.engine.connectMedia(player);
    channel.setVolume(track.volume * 100);
    this.current = { player, url, channel };
    player.onended = () => {
      if (this.current?.player !== player) return;
      this.stop();
      void this.host.call('musicFinished', [track.generation]);
    };
    player.src = url;
    this.resume();
  }

  resume() {
    const player = this.current?.player;
    if (this.live && player?.paused && !player.ended) void player.play().catch(error => {
      if (this.current?.player === player && error.name !== 'NotAllowedError' && error.name !== 'AbortError')
        console.warn('Table music unavailable', error);
    });
  }

  visibility(live: boolean) {
    this.live = live;
    if (live) this.resume();
    else this.current?.player.pause();
  }

  private stop() {
    if (!this.current) return;
    const { player, url, channel } = this.current;
    this.current = undefined;
    player.onended = null;
    player.pause();
    player.removeAttribute('src');
    channel.close();
    URL.revokeObjectURL(url);
  }

  close() {
    this.closed = true;
    this.stop();
  }
}
