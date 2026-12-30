// Resolve the current library snapshot again just before saving. Never consult
// development aliases, global scores, settings, thumbnails or cached bakes.
import { loadLibrary, readLibraryBlob, readRom, tableMedia, listPacks, parseTableFile } from '../library';
import { mediaSources } from './media';
import { cabinetSources } from './cabinet';
import type { PrintMappings } from './cabinet.worker';
import { inspectBundle } from './transfer';
import type { ExportRequest } from './protocol';

export async function selectBundle(id: string) {
  const [tables, source, glass] = await Promise.all([
    loadLibrary(), readLibraryBlob(id), readLibraryBlob('directb2s:' + id),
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
  let hasProfile = false;
  let panels: PrintMappings | undefined;
  if (table.bundleId) {
    const { index } = await inspectBundle(source);
    hasProfile = index.files.some(entry => entry.role === 'profile');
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
  if (!hasProfile && !problem) {
    // Upgrade pre-catalog entries on first export. Only the original VPX
    // digest can match a reviewed profile, including on a renamed table.
    if (table.reviewedEdition === undefined && source instanceof File && table.fileVersion) {
      const { meta } = await parseTableFile(source);
      table.reviewedEdition = meta.reviewedEdition;
      table.mediaKey = meta.mediaKey;
    }
    if (table.reviewedEdition) {
      const art = await cabinetSources(table.reviewedEdition, tables);
      if (!table.bundleId) panels = art.panels;
      for (const item of art.files) {
        request.sources.push(item);
        const label = item.path === 'launcher.json'
          ? art.fallback ? 'Cabinet · donor unavailable · house style'
            : art.automatic ? 'Cabinet · automatic' : 'Cabinet · reviewed profile'
          : item.path;
        files.push([label, item.blob.size]);
      }
    }
  }
  if (!table.bundleId && !problem) {
    try {
      // Earlier library records discarded the media key on script-only tables.
      if (!('mediaKey' in table) && source instanceof File && (await listPacks()).length) {
        table.mediaKey = (await parseTableFile(source)).meta.mediaKey;
      }
      const media = await tableMedia(table);
      for (const item of await mediaSources(media)) {
        request.sources.push(item);
        const label = item.path === 'pinup.pupzip' ? 'PuP-Pack · ' + media.pack!.layout
          : item.path === 'display.dmdpack' ? 'FlexDMD / UltraDMD'
          : item.path === 'companions.bin' ? `${media.music?.size ?? 0} tracks · ${media.originals?.size ?? 0} external files`
          : item.path;
        files.push([label, item.blob.size]);
      }
    } catch (error) {
      problem = 'External media · ' + (error instanceof Error ? error.message : String(error));
    }
  }
  request.originalBytes = files.reduce((sum, [, size]) => sum + size, 0);
  return { request, review: { filename, files, problem, panels } };
}
