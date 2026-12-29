import { addRom, addRomBlob } from '../wasm/vpw_player.js';

/** Ordinary boards consume a complete ZIP. Large SPIKE images need random
 * access and can be larger than the space left in the WASM heap. */
export async function provideWorkerRom(name: string, zip: Blob): Promise<void> {
  const pagingThreshold = 32 * 1024 * 1024;
  if (zip.size >= pagingThreshold && typeof FileReaderSync !== 'undefined') {
    addRomBlob(name, zip);
  } else {
    addRom(name, new Uint8Array(await zip.arrayBuffer()));
  }
}
