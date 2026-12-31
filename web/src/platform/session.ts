// Platform services required by a running table. All UI geometry lives in vpw-ui.
import * as player from '../lib/player';
import { scriptLibraries } from '../lib/tableCompanions';
import { readBackglass, readBundleRom, tableMedia, readTableFile, readLibraryBlob } from '../lib/library';
import { startAudio, stopAudio } from '../lib/audio';
import { settings } from '../lib/settings';
import type { TableEntry } from '../lib/types';
import type { Dispatch } from './surface';
import { PinUpDecoder } from './pinUpDecoder';
import { FlexVideoDecoder } from './flexVideoDecoder';
import { TableMusic } from './tableMusic';
import { GameHistory } from './gameHistory';

export class Session {
  private history?: GameHistory;
  private music?: TableMusic;
  private pinUp?: PinUpDecoder;
  private flexVideo?: FlexVideoDecoder;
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

  async launch(table?: TableEntry, debug?: string, ranked = false) {
    if (!table && !debug) throw new Error('Missing table');
    const url = '/debug-assets/' + encodeURIComponent(debug ?? '') + '.vpx';
    const rom = this.query.get('rom') ?? (debug === 'f14' ? 'f14_l1' : '');
    const firmware = table?.rom ?? { status: 'required' as const, name: rom, zip: rom + '.zip', alternates: [] };
    this.needsRom = firmware.status !== 'none';
    const bytes = table ? async () => {
      if (!ranked) return readTableFile(table.id);
      const bundle = await readLibraryBlob(table.id);
      if (!bundle) throw new Error('Missing ranked bundle');
      return new Uint8Array(await bundle.arrayBuffer());
    } : async () => {
      const response = await fetch(url);
      if (!response.ok) throw new Error(response.statusText);
      return new Uint8Array(await response.arrayBuffer());
    };
    try {
      const history = table && import.meta.env.VITE_ONLINE === 'true' ? GameHistory.open(table, ranked) : undefined;
      const seed = ranked ? (await history)?.challenge?.seed : undefined;
      if (ranked && !seed) throw new Error('Could not start a ranked game. Check your connection and sign in again.');
      const media = table && !ranked ? await tableMedia(table) : {};
      await player.loadTable(table ? 'db:' + table.id : 'url:' + url, bytes, firmware,
        table && !ranked ? () => readBackglass(table.id) : undefined,
        media.display ? async () => new Uint8Array(await media.display!.arrayBuffer()) : undefined,
        !ranked && table?.bundleId && table.rom.embedded && table.rom.name
          ? await readBundleRom(table.id, table.rom.name) : undefined,
        ranked ? '{}' : await scriptLibraries(media.originals), seed);
      await player.setTelemetry(true);
      this.history = await history;
      await this.history?.start();
      const s = settings();
      void player.setEnvironment(s.environment);
      void player.setFlat(s.flat || this.query.get('flat') === '1');
      void player.setAdaptive(s.adaptive);
      void player.setMix(s.volumeMachine, s.volumeTable);
      this.disconnect = player.connectInput(() => this.visible);
      this.running = true;
      this.pinUp = await PinUpDecoder.open(media.pack, !!table?.bundleId).catch(error => {
        console.warn('PinUp pack unavailable', error);
        return undefined;
      });
      this.flexVideo = await FlexVideoDecoder.open();
      this.music = table ? await TableMusic.open(media.music).catch(error => {
        console.warn('Table music unavailable', error);
        return undefined;
      }) : undefined;
      await this.dispatch('game');
      this.music?.visibility(this.visible);
      this.flexVideo?.visibility(this.visible);
      this.pinUp?.visibility(this.visible);
      this.timer = window.setInterval(() => void this.poll(), 250);
    } catch (error) {
      this.music?.close();
      this.pinUp?.close();
      this.flexVideo?.close();
      await player.stopTable();
      throw error;
    }
  }

  private async poll() {
    if (!this.visible || this.polling) return;
    this.polling = true;
    try {
      const [loop, backbox, playfield] = await Promise.all([
        player.loopStats(), player.backboxRect(), player.playfieldRect(), this.music?.poll(), this.history?.collect(),
      ]);
      if (loop && this.visible) await this.dispatch('stats', {
        ...loop, backbox: !!backbox, backboxRect: backbox, playfield, needsRom: this.needsRom,
      });
    } finally { this.polling = false; }
  }

  visibility(live: boolean) {
    if (this.visible === live) return;
    this.visible = live;
    this.music?.visibility(live);
    this.pinUp?.visibility(live);
    this.flexVideo?.visibility(live);
    if (!live && this.running) {
      void player.releaseAllKeys();
      player.releasePlunger();
    }
  }

  audioGesture() {
    if (this.running) {
      this.pinUp?.audioGesture();
      this.music?.resume();
      void startAudio();
    }
  }

  async quit() {
    this.music?.close();
    this.music = undefined;
    this.flexVideo?.close();
    this.flexVideo = undefined;
    this.pinUp?.close();
    this.pinUp = undefined;
    await player.saveMachineState();
    this.running = false;
    this.disconnect?.();
    this.disconnect = undefined;
    window.clearInterval(this.timer);
    await this.history?.collect(true);
    this.history = undefined;
    await player.stopTable();
    await stopAudio();
    if (import.meta.env.DEV && location.pathname.startsWith('/debug')) history.pushState(null, '', '/');
    await this.dispatch('quit');
  }
}
