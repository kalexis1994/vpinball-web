/// <reference lib="webworker" />
import init, { renderPreview } from '../wasm/vpw_player.js';
import wasmUrl from '../wasm/vpw_player_bg.wasm?url';
import { readTableFile } from './library';

const engine = init({ module_or_path: wasmUrl });
self.onmessage = async ({ data: id }: MessageEvent<string>) => {
  try {
    await engine;
    const picture = renderPreview(await readTableFile(id));
    const bytes = picture.buffer as ArrayBuffer;
    (self as DedicatedWorkerGlobalScope).postMessage({ bytes }, [bytes]);
  } catch (error) {
    (self as DedicatedWorkerGlobalScope).postMessage({ error: String(error) });
  }
};
