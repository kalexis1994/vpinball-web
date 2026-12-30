import { readZipEntry, type ZipEntry } from './archive';
import { safeRelative } from './bundle/packArchive';

const MiB = 1024 * 1024;
// Uncompressed PCM collections can exceed 512 MiB. Keep per-track and total
// limits identical on ZIP import, bundle export and offline restoration.
export function checkMusicLimits(bytes: number, total: number, count: number) {
  if (bytes > 80 * MiB || total > 768 * MiB || count > 512)
    throw new Error('Table music exceeds import limits');
}
export const isScript = (path: string) => /^(?:scripts\/)?[^/\\]+\.vbs$/i.test(path);
export const isArtwork = (path: string) =>
  /^(?:(?:backglass|dmd|wheel|topper)\/.+|[^/]*wheel[^/]*)\.(?:png|webp|jpe?g|gif|mov|mp4|webm)$/i.test(path);

// Unrelated tables and PuP trees may share the outer ZIP. Only associate
// launcher artwork outside the table directory when ownership is unambiguous.
export async function collectOriginals(archive: File, table: ZipEntry, entries: ZipEntry[],
  originals: Map<string, Blob>, single: boolean) {
  const directory = table.path.slice(0, -table.name.length);
  let scripts = 0, art = 0;
  for (const entry of entries) {
    const local = entry.path.startsWith(directory);
    const path = local ? entry.path.slice(directory.length) : entry.path;
    if (local && isScript(path)) {
      if ((scripts += entry.size) > 4 * MiB) throw new Error('Table scripts exceed import limits');
    } else if (single && isArtwork(path)) {
      if (entry.size > 64 * MiB || (art += entry.size) > 256 * MiB)
        throw new Error('Table artwork exceeds import limits');
    } else continue;
    if (!safeRelative(path) || originals.has(path)) throw new Error('Invalid external file path');
    const bytes = await readZipEntry(archive, entry);
    if (bytes.length !== entry.size) throw new Error('Invalid external file size');
    originals.set(path, new Blob([bytes as BlobPart]));
  }
}

export async function collectMusic(archive: File, table: ZipEntry, entries: ZipEntry[]) {
  const tracks = new Map<string, Blob>();
  const directory = table.path.slice(0, -table.name.length).toLowerCase() + 'music/';
  let total = 0;
  for (const entry of entries) {
    const path = entry.path.toLowerCase();
    if (!path.startsWith(directory) || !/\.(mp3|ogg|wav|m4a)$/.test(path)) continue;
    const relative = entry.path.slice(directory.length);
    if (!safeRelative(relative) || tracks.has(relative)) throw new Error('Invalid music path');
    total += entry.size;
    checkMusicLimits(entry.size, total, tracks.size + 1);
    const bytes = await readZipEntry(archive, entry);
    if (bytes.length !== entry.size) throw new Error('Invalid music entry size');
    tracks.set(relative, new Blob([bytes as BlobPart]));
  }
  return tracks;
}

export async function scriptLibraries(originals?: Map<string, Blob>) {
  const scripts = new Map<string, string>();
  for (const [path, file] of originals ?? []) {
    if (!isScript(path)) continue;
    const name = path.split('/').pop()!.toLowerCase();
    if (scripts.has(name)) throw new Error('Duplicate script library ' + name);
    scripts.set(name, await file.text());
  }
  return JSON.stringify(Object.fromEntries(scripts));
}
