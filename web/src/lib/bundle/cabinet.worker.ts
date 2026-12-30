/// <reference lib="webworker" />
import init, { cabinetDonor, cabinetFiles } from '../../wasm/vpw_player.js';
import wasmUrl from '../../wasm/vpw_player_bg.wasm?url';
import type { BundleSource } from './protocol';

export type PrintMappings = Record<string, { source: { kind: string; id?: string } }>;
export type CabinetResult = { files: BundleSource[]; fallback: boolean; automatic: boolean; panels: PrintMappings };

self.onmessage = async ({ data }: MessageEvent<{ edition: string; source?: Blob }>) => {
  try {
    await init({ module_or_path: wasmUrl });
    const key = cabinetDonor(data.edition);
    if (key && !('source' in data)) {
      self.postMessage({ key });
      return;
    }
    const source = data.source;
    const bytes = source ? new Uint8Array(await source.arrayBuffer()) : new Uint8Array();
    const entries = cabinetFiles(data.edition, bytes) as [string, Uint8Array<ArrayBuffer>][];
    const files = entries.map(([path, content]) => ({ path, blob: new Blob([content]) }));
    const profile = files.find(f => f.path === 'launcher.json')!;
    const metadata = JSON.parse(await profile.blob.text());
    const fallback = metadata.fallback === 'house';
    const automatic = metadata.artwork === 'automatic';
    self.postMessage({ files, fallback, automatic, panels: metadata.panels } satisfies CabinetResult);
  } catch (error) {
    self.postMessage({ error: String(error) });
  }
};
