// Platform services required by a running table. All UI geometry lives in vpw-ui.
import * as player from '../lib/player';
import { putThumbnail, readTableFile } from '../lib/library';
import { startAudio, stopAudio } from '../lib/audio';
import { settings } from '../lib/settings';
import type { TableEntry } from '../lib/types';
import type { Dispatch } from './surface';

export class Session {
  private disconnect?: () => void;
  private timer?: number;
  private running = false;
  private needsRom = false;
  private polling = false;
  private visible = false;
  private query = new URLSearchParams(location.search);

  constructor(private dispatch: Dispatch) {
    document.addEventListener('visibilitychange', () => {
      if (document.hidden && this.running) void player.saveMachineState();
    });
  }

  async debug() {
    const table = this.query.get('table') ?? 'f14';
    await this.dispatch('debug', table);
    await this.launch(undefined, table);
  }

  async launch(table?: TableEntry, debug?: string) {
    if (!table && !debug) throw new Error('Missing table');
    const url = '/debug-assets/' + encodeURIComponent(debug ?? '') + '.vpx';
    const rom = this.query.get('rom') ?? (debug === 'f14' ? 'f14_l1' : '');
    const firmware = table?.rom ?? { status: 'required' as const, name: rom, zip: rom + '.zip', alternates: [] };
    this.needsRom = firmware.status !== 'none';
    const bytes = table ? () => readTableFile(table.id) : async () => {
      const response = await fetch(url);
      if (!response.ok) throw new Error(response.statusText);
      return new Uint8Array(await response.arrayBuffer());
    };
    try {
      await player.loadTable(table ? 'db:' + table.id : 'url:' + url, bytes, firmware);
      await player.setTelemetry(true);
      const s = settings();
      await player.setCameraView(s.camera);
      void player.setEnvironment(s.environment);
      void player.setFlat(s.flat || this.query.get('flat') === '1');
      void player.setAdaptive(s.adaptive);
      void player.setMix(s.volumeMachine, s.volumeTable);
      if (table && !table.thumbMime) {
        try {
          const picture = await player.shoot();
          if (picture?.length) await putThumbnail(table.id, picture, 'image/jpeg');
        } catch (error) { console.warn('Thumbnail unavailable', error); }
      }
      this.disconnect = player.connectInput(player.playerCanvas());
      this.running = true;
      await this.dispatch('game');
      this.timer = window.setInterval(() => void this.poll(), 250);
    } catch (error) {
      await player.stopTable();
      throw error;
    }
  }

  private async poll() {
    if (!this.visible || this.polling) return;
    this.polling = true;
    try {
      const [loop, backbox, playfield] = await Promise.all([
        player.loopStats(), player.backboxRect(), player.playfieldRect(),
      ]);
      if (loop && this.visible) await this.dispatch('stats', {
        ...loop, backbox: !!backbox, playfield, needsRom: this.needsRom,
      });
    } finally { this.polling = false; }
  }

  visibility(live: boolean) {
    if (this.visible === live) return;
    this.visible = live;
    if (!live && this.running) {
      void player.releaseAllKeys();
      player.releasePlunger();
    }
  }

  audioGesture() {
    if (this.running) void startAudio();
  }

  async quit() {
    await player.saveMachineState();
    this.running = false;
    this.disconnect?.();
    this.disconnect = undefined;
    window.clearInterval(this.timer);
    await player.stopTable();
    await stopAudio();
    if (import.meta.env.DEV && location.pathname.startsWith('/debug')) history.pushState(null, '', '/');
    await this.dispatch('quit');
  }
}
