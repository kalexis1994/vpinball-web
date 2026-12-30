import { readZipEntry, type ZipEntry } from './archive';

export function isFlexMedia(path: string): boolean {
  return /(?:^|\/)[^/]+\.(flex|ultra)dmd\//i.test(path);
}

// Keep the project folder relative to its VPX. Rust resolves ProjectFolder
// and media names, including nested image sequences, inside this namespace.
export async function collectFlexMedia(zip: File, table: ZipEntry, entries: ZipEntry[]): Promise<Blob | undefined> {
  const directory = table.path.slice(0, -table.name.length);
  const parts: BlobPart[] = [];
  const encoder = new TextEncoder();
  let total = 0;
  for (const entry of entries) {
    if (!entry.path.startsWith(directory)) continue;
    const relative = entry.path.slice(directory.length);
    if (!/^[^/]+\.(flex|ultra)dmd\/.+\.(png|bmp|gif|fnt|jpe?g|mp4|m4v|webm|ogv|mov)$/i.test(relative) || relative.split('/').includes('..')) continue;
    const path = encoder.encode(relative);
    total += 6 + path.length + entry.size;
    if (path.length > 1024 || entry.size > 32 * 1024 ** 2 || total > 128 * 1024 ** 2 || parts.length >= 3 * 16384)
      throw new Error('FlexDMD media exceeds import limits');
    const bytes = await readZipEntry(zip, entry);
    if (bytes.length !== entry.size) throw new Error('Invalid FlexDMD entry size');
    const header = new DataView(new ArrayBuffer(6));
    header.setUint16(0, path.length, true);
    header.setUint32(2, bytes.length, true);
    parts.push(header.buffer, path, bytes as BlobPart);
  }
  return parts.length ? new Blob(parts) : undefined;
}
