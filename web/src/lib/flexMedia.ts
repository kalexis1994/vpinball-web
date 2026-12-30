import { readZipEntry, type ZipEntry } from './archive';
import { LegacyVideo, legacyFormats } from './legacyVideo';

export function isFlexMedia(path: string): boolean {
  return /(?:^|\/)[^/]+\.(flex|ultra)dmd\//i.test(path);
}

// Keep the project folder relative to its VPX. Rust resolves ProjectFolder
// and media names, including nested image sequences, inside this namespace.
export async function collectFlexMedia(zip: File, table: ZipEntry, entries: ZipEntry[],
  progress?: (file: string, done: number, total: number) => void,
  originals?: Map<string, Blob>): Promise<Blob | undefined> {
  const directory = table.path.slice(0, -table.name.length);
  const media = entries.filter(e => e.path.startsWith(directory)
    && /^[^/]+\.(flex|ultra)dmd\//i.test(e.path.slice(directory.length)) && !e.path.split('/').includes('..'));
  const supplied = new Set(media.map(e => e.path.toLowerCase()));
  // Keep inputs that the playback representation would otherwise discard,
  // including legacy video before its ArrayBuffer transfers to the converter.
  if (originals) {
    let total = 0;
    for (const entry of media) {
      if (playable.test(entry.path)) continue;
      const path = entry.path.slice(directory.length);
      if (entry.size > 32 << 20 || (total += entry.size) > 256 << 20 || originals.size >= 16384)
        throw new Error('Original display media exceeds import limits');
      const bytes = await readZipEntry(zip, entry);
      if (bytes.length !== entry.size || originals.has(path)) throw new Error('Invalid original media entry');
      originals.set(path, new Blob([bytes as BlobPart]));
    }
  }
  let converter: LegacyVideo | undefined;
  try {
    return await bundle(media, async (entry, index, format) => {
      const original = originals?.get(entry.path.slice(directory.length));
      const bytes = original ? new Uint8Array(await original.arrayBuffer()) : await readZipEntry(zip, entry);
      if (bytes.length !== entry.size) throw new Error('Invalid FlexDMD entry size');
      if (!format) return bytes;
      progress?.(entry.name, index, media.length);
      converter ??= new LegacyVideo();
      try { return await converter.convert(bytes, format); }
      catch (error) { throw new Error(entry.name + ': ' + error); }
    }, directory, supplied);
  } finally {
    converter?.close();
  }
}

const playable = /\.(png|bmp|gif|fnt|jpe?g|mp4|m4v|webm|ogv|mov)$/i;

async function bundle(entries: ZipEntry[], read: (entry: ZipEntry, index: number, format?: string) => Promise<Uint8Array>,
  directory: string, supplied: Set<string>) {
  const parts: BlobPart[] = [];
  const encoder = new TextEncoder();
  let total = 0;
  for (const [index, entry] of entries.entries()) {
    const relative = entry.path.slice(directory.length);
    const format = legacyFormats.get(relative.split('.').pop()!.toLowerCase());
    if (format ? supplied.has(entry.path.toLowerCase() + '.webm')
               : !playable.test(relative)) continue;
    const path = encoder.encode(relative + (format ? '.webm' : ''));
    if (path.length > 1024 || entry.size > 32 * 1024 ** 2 || parts.length >= 3 * 16384)
      throw new Error('FlexDMD media exceeds import limits');
    const bytes = await read(entry, index, format);
    total += 6 + path.length + bytes.length;
    if (total > 128 * 1024 ** 2) throw new Error('FlexDMD media exceeds import limits');
    const header = new DataView(new ArrayBuffer(6));
    header.setUint16(0, path.length, true);
    header.setUint32(2, bytes.length, true);
    parts.push(header.buffer, path, bytes as BlobPart);
  }
  return parts.length ? new Blob(parts) : undefined;
}
