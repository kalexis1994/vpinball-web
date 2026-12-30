import type { StoredPack } from '../library';
import type { BundleIndex, BundleSource } from './protocol';
import { checkPack, packArchive, safeRelative } from './packArchive';
import { checkMusicLimits, isArtwork, isScript } from '../tableCompanions';

export interface TableMedia {
  pack?: StoredPack;
  display?: Blob;
  music?: Map<string, Blob>;
  // Originals include legacy clips and extra files ignored by the DMD decoder.
  originals?: Map<string, Blob>;
}

interface Directory {
  version: 1;
  pinup?: { root: string; layout: string };
  display: boolean;
  files: { path: string; size: number; kind: 'music' | 'original' }[];
}

const MiB = 1024 * 1024;
const invalid = () => new Error('Invalid external media directory');

function unpackFiles(directory: Directory, data?: Blob): TableMedia {
  if (directory.version !== 1 || typeof directory.display !== 'boolean'
      || !Array.isArray(directory.files) || directory.files.length > 17000) throw invalid();
  const music = new Map<string, Blob>();
  const originals = new Map<string, Blob>();
  const seen = new Set<string>();
  let offset = 0, audioSize = 0, scriptSize = 0, originalSize = 0, artSize = 0;
  for (const { path, size, kind } of directory.files) {
    if (!data || !safeRelative(path) || !Number.isSafeInteger(size) || size < 0) throw invalid();
    const key = path.toLowerCase();
    if (seen.has(kind + '/' + key)) throw invalid();
    seen.add(kind + '/' + key);
    const blob = data.slice(offset, offset + size);
    if (kind === 'music') {
      if (!/\.(mp3|ogg|wav|m4a)$/.test(key)) throw invalid();
      audioSize += size;
      checkMusicLimits(size, audioSize, music.size + 1);
      music.set(key, blob);
    } else if (kind === 'original') {
      if (size > 64 * MiB) throw invalid();
      if (isScript(key)) {
        if ((scriptSize += size) > 4 * MiB) throw invalid();
      } else if (isArtwork(key)) {
        if ((artSize += size) > 256 * MiB) throw invalid();
      } else if (!/^[^/]+\.(ultra|flex)dmd\//.test(key) || (originalSize += size) > 256 * MiB) throw invalid();
      originals.set(path, blob);
    } else throw invalid();
    offset += size;
  }
  if (offset !== (data?.size ?? 0) || Boolean(data) !== (directory.files.length > 0)) throw invalid();
  return { music, originals };
}

// Validate the existing FlexDMD wire format without copying the entire project.
async function checkDisplay(display: Blob, originals?: Map<string, Blob>) {
  if (!display.size || display.size > 128 * MiB) throw invalid();
  const decoder = new TextDecoder('utf-8', { fatal: true });
  const paths = new Set<string>();
  let offset = 0;
  while (offset < display.size) {
    const header = new DataView(await display.slice(offset, offset + 1030).arrayBuffer());
    if (header.byteLength < 6) throw invalid();
    const length = header.getUint16(0, true);
    const size = header.getUint32(2, true);
    if (length > 1024 || size > 32 * MiB || header.byteLength < 6 + length) throw invalid();
    const name = decoder.decode(new Uint8Array(header.buffer, 6, length));
    const key = name.toLowerCase();
    if (!safeRelative(name) || !/^[^/]+\.(ultra|flex)dmd\//.test(key)
        || paths.has(key) || paths.size >= 16384) throw invalid();
    paths.add(key);
    if (/\.(wmv|asf|avi|mpg|mpeg)\.webm$/.test(key) && !originals?.has(name.slice(0, -5)))
      throw new Error('Original video missing. Reimport the source table ZIP before exporting.');
    offset += 6 + length + size;
  }
  if (offset !== display.size) throw invalid();
}

export async function mediaSources(media: TableMedia): Promise<BundleSource[]> {
  const sources: BundleSource[] = [];
  const directory: Directory = { version: 1, display: !!media.display, files: [] };
  if (media.pack) {
    const { root, layout } = media.pack;
    directory.pinup = { root, layout };
    sources.push({ path: 'pinup.pupzip', blob: await packArchive(media.pack) });
  }
  if (media.display) {
    await checkDisplay(media.display, media.originals);
    sources.push({ path: 'display.dmdpack', blob: media.display });
  }
  const parts: Blob[] = [];
  for (const [kind, map] of [['music', media.music], ['original', media.originals]] as const) {
    for (const [path, blob] of map ?? []) {
      directory.files.push({ path, size: blob.size, kind });
      parts.push(blob);
    }
  }
  if (parts.length) {
    const blob = new Blob(parts);
    unpackFiles(directory, blob);
    sources.push({ path: 'companions.bin', blob });
  }
  if (sources.length) {
    const blob = new Blob([JSON.stringify(directory)]);
    if (blob.size > MiB) throw invalid();
    sources.push({ path: 'media.json', blob });
  }
  return sources;
}

export async function openMedia(source: Blob, index: BundleIndex): Promise<TableMedia> {
  const entries = index.files.filter(f => f.role === 'media');
  if (!entries.length) return {};
  const slice = (path: string) => {
    const entry = entries.find(f => f.path === path);
    return entry && source.slice(entry.offset, entry.offset + entry.stored_size);
  };
  const manifest = slice('media.json');
  if (!manifest || manifest.size > MiB) throw invalid();
  const directory: Directory = JSON.parse(await manifest.text());
  const media = unpackFiles(directory, slice('companions.bin'));
  media.display = slice('display.dmdpack');
  const archive = slice('pinup.pupzip');
  if (!!media.display !== directory.display || !!archive !== !!directory.pinup) throw invalid();
  if (media.display) await checkDisplay(media.display, media.originals);
  if (archive && directory.pinup) {
    const { root, layout } = directory.pinup;
    media.pack = { root, layout, archive };
    if (!(await checkPack(media.pack)).dedicated) throw invalid();
  }
  return media;
}
