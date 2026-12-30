// Resolve the current library snapshot again just before saving. Never consult
// development aliases, global scores, settings, thumbnails or cached bakes.
import { loadLibrary, readLibraryBlob, readMusic, readRom, listPacks } from '../library';
import { inspectBundle } from './transfer';
import type { ExportRequest } from './protocol';

export async function selectBundle(id: string) {
  const [tables, source, glass, media, music, packs] = await Promise.all([
    loadLibrary(), readLibraryBlob(id), readLibraryBlob('directb2s:' + id),
    readLibraryBlob('flexdmd:' + id), readMusic(id), listPacks(),
  ]);
  const table = tables.find(entry => entry.id === id);
  if (!table || !source) throw new Error('The selected table is no longer available.');
  const { fileName, rom } = table;
  if (!/\.vp[xb]$/i.test(fileName)) throw new Error('Select a VPX or VPB file.');
  const stem = fileName.replace(/\.[^.]+$/, '');
  const filename = stem + '.vpb';
  const request: ExportRequest = { kind: 'export', sources: [{ path: fileName, blob: source }] };
  const files: [string, number][] = [];
  let problem = '';
  if (table.bundleId) {
    const { index } = await inspectBundle(source);
    if (index.firmware.status === 'embedded') request.romSet = index.firmware.set;
    for (const entry of index.files) {
      if (glass && entry.role === 'backglass') continue;
      files.push([entry.path, entry.original_size]);
    }
  } else {
    files.push([fileName, source.size]);
  }
  if (!request.romSet && rom.status !== 'none') {
    if (rom.name) {
      const zip = await readRom(rom.name);
      if (zip) {
        request.romSet = rom.name;
        const path = zip instanceof File ? zip.name : rom.name + '.zip';
        request.sources.push({ path, blob: zip });
        files.push([path, zip.size]);
      } else problem = 'Missing firmware · ' + rom.name + '.zip';
    } else problem = 'The required ROM could not be identified.';
  }
  if (glass) {
    const path = glass instanceof File ? glass.name : stem + '.directb2s';
    request.sources.push({ path, blob: glass });
    files.push([path, glass.size]);
  }
  const pack = packs.some(key => key.toLowerCase() === rom.name?.toLowerCase());
  if (media || music?.size || pack) problem = 'External media export is not supported yet.';
  request.originalBytes = files.reduce((sum, [, size]) => sum + size, 0);
  return { request, review: { filename, files, problem } };
}
