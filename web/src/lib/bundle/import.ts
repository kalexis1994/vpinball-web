import { inspectBundle, extractEntry, type TransferResult } from './transfer';

// The library retains the original File. The VPX parser sees the same artwork
// and backglass ranges but never buffers a multi-GB stored firmware ZIP.
function playerView(blob: Blob, info: TransferResult): Blob {
  if (!info.footer) return blob;
  const parts = info.index.files.filter(f => f.role !== 'firmware' && f.role !== 'media')
    .map(f => blob.slice(f.offset, f.offset + f.stored_size));
  return new Blob([blob.slice(0, 8), ...parts, info.footer]);
}

export async function playbackBlob(blob: Blob) {
  return playerView(blob, await inspectBundle(blob));
}

export async function inspectImport(file: File) {
  const info = await inspectBundle(file);
  const { files, firmware } = info.index;
  for (const [i, entry] of files.entries()) {
    if (entry.role === 'table') continue; // Checked by Rust while reading the table summary.
    if (entry.role === 'backglass' && entry.original_size > 64 << 20) {
      throw new Error('DirectB2S exceeds 64 MiB');
    }
    let first = true;
    await extractEntry(file, i, new WritableStream<Uint8Array>({
      write(bytes) {
        if (first && entry.role === 'firmware' &&
            (bytes[0] !== 80 || bytes[1] !== 75 || bytes[2] !== 3 || bytes[3] !== 4)) {
          throw new Error('Invalid embedded firmware ZIP');
        }
        first = false;
      },
    }));
  }
  const digest = new Uint8Array(await file.slice(-32).arrayBuffer());
  if (files.some(f => f.role === 'media')) {
    const { openMedia } = await import('./media');
    await openMedia(file, info.index);
  }
  return {
    identity: Array.from(digest, n => n.toString(16).padStart(2, '0')).join(''),
    view: playerView(file, info),
    set: firmware.status === 'embedded' ? firmware.set : undefined,
  };
}

export async function scopedFirmware(blob: Blob, set: string) {
  const { index } = await inspectBundle(blob);
  const i = index.files.findIndex(file => file.role === 'firmware');
  if (i < 0 || index.firmware.status !== 'embedded'
      || index.firmware.set.toLowerCase() !== set.toLowerCase()) {
    throw new Error('Missing table firmware ' + set);
  }
  const entry = index.files[i];
  if (entry.codec === 'stored') return blob.slice(entry.offset, entry.offset + entry.stored_size);
  // Nonstandard writers may compress the ZIP. Keep chunks as browser-owned
  // Blobs rather than accumulating a single JS ArrayBuffer.
  const parts: Blob[] = [];
  await extractEntry(blob, i, new WritableStream({ write(chunk) { parts.push(new Blob([chunk])); } }));
  return new Blob(parts);
}
