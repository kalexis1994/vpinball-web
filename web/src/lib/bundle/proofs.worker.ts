/// <reference lib="webworker" />
import init, { CabinetProofs } from '../../wasm/vpw_player.js';
import wasmUrl from '../../wasm/vpw_player_bg.wasm?url';
import type { PrintMappings } from './cabinet.worker';
import type { BundleSource } from './protocol';

type Setup = { panels: PrintMappings; sources: BundleSource[] };
export type ProofRequest = { key: string; mapping: unknown; revision: number };

async function decode({ panels, sources }: Setup) {
  await init({ module_or_path: wasmUrl });
  const needsTable = Object.values(panels).some(m => m.source.kind === 'vpx');
  const bytes = needsTable ? new Uint8Array(await sources[0].blob.arrayBuffer()) : new Uint8Array();
  const proofs = new CabinetProofs(bytes, JSON.stringify(panels));
  for (const [key, { source }] of Object.entries(panels)) {
    if (source.kind !== 'asset') continue;
    const file = sources.find(item => item.path === source.id);
    if (file) proofs.addPrint(JSON.stringify(key), new Uint8Array(await file.blob.arrayBuffer()));
  }
  return proofs;
}

let pending: Promise<CabinetProofs>;
let latest: number;
self.onmessage = async ({ data }: MessageEvent<ProofRequest & { setup?: Setup }>) => {
  latest = data.revision;
  try {
    if (data.setup) pending = decode(data.setup);
    const proofs = await pending;
    if (data.revision !== latest) return;
    const image = proofs.render(JSON.stringify(data.key), JSON.stringify(data.mapping));
    (self as DedicatedWorkerGlobalScope).postMessage({ revision: latest, image }, [image.buffer]);
  } catch (error) {
    self.postMessage({ revision: data.revision, error: String(error) });
  }
};
