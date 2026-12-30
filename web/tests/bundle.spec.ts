import { expect, test } from '@playwright/test';
import { createHash } from 'node:crypto';
import { createReadStream, writeFileSync } from 'node:fs';
import { join } from 'node:path';

test.beforeEach(async ({ page }) => {
  await page.goto('/src/lib/library.ts');
});

const missingFirmwareTable = process.env.VPW_MISSING_FIRMWARE_TABLE;
if (missingFirmwareTable) test('a recognized edition without firmware still renders a preview and blocks incomplete export', async ({ page }) => {
  test.setTimeout(180000);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(missingFirmwareTable)) hash.update(chunk);
  await page.goto('/');
  await page.evaluate(() => {
    const input = document.createElement('input');
    input.type = 'file';
    input.id = 'fixture';
    document.body.appendChild(input);
  });
  await page.locator('#fixture').setInputFiles(missingFirmwareTable);
  const result = await page.evaluate(async () => {
    const { addTable } = await import('/src/lib/library.ts');
    const { selectBundle } = await import('/src/lib/bundle/selection.ts');
    const file = document.querySelector<HTMLInputElement>('#fixture')!.files![0];
    const entry = await addTable(file);
    const { review } = await selectBundle(entry.id);
    const { default: Preview } = await import('/src/lib/preview.worker.ts?worker');
    const worker = new Preview();
    const bytes = await new Promise<ArrayBuffer>((resolve, reject) => {
      worker.onmessage = ({ data }) => data.error ? reject(new Error(data.error)) : resolve(data.bytes);
      worker.onerror = event => reject(new Error(event.message));
      worker.postMessage(entry.id);
    });
    worker.terminate();
    const bitmap = await createImageBitmap(new Blob([bytes]));
    return {
      edition: entry.reviewedEdition, problem: review.problem,
      width: bitmap.width, height: bitmap.height, picture: Array.from(new Uint8Array(bytes)),
    };
  });
  expect(result.edition).toBe(hash.digest('hex'));
  expect(result.problem).toContain('Missing firmware');
  expect([result.width, result.height]).toEqual([960, 540]);
  if (process.env.VPW_CABINET_SHOTS) {
    writeFileSync(join(process.env.VPW_CABINET_SHOTS, 'missing-firmware.jpg'), Buffer.from(result.picture));
  }
});

test('bundle identity separates editions and embedded firmware stays private', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const storage = await import('/src/lib/library.ts');
    const { exportBundle } = await import('/src/lib/bundle/transfer.ts');
    const { inspectImport } = await import('/src/lib/bundle/import.ts');
    const { selectBundle } = await import('/src/lib/bundle/selection.ts');
    const zip = (revision: number) => new File([new Uint8Array([80, 75, 3, 4, revision])], 'set.zip');
    await storage.addRom(zip(1));
    const ids = [];
    for (const revision of [2, 3, 2]) {
      const parts = [];
      const report = await exportBundle({ kind: 'export', romSet: 'set', sources: [
        { path: 'table.vpx', blob: new Blob(['fixture']) },
        { path: 'set.zip', blob: zip(revision) },
        { path: 'artwork.png', blob: new Blob(['art']) },
      ] }, new WritableStream({ write(bytes) { parts.push(bytes); } }));
      const file = new File(parts, 'Edition.vpb');
      const { identity } = await inspectImport(file);
      const rom = { name: 'set', status: 'required', embedded: true, alternates: [] };
      const entry = await storage.addTable(file, { meta: { bundleId: identity, rom }, screenshot: null });
      ids.push(entry.id);
      const { request } = await selectBundle(entry.id);
      const copied = await exportBundle(request, new WritableStream());
      if (JSON.stringify(copied.index) !== JSON.stringify(report.index)) throw new Error('Bundle changed');
      if (copied.readBytes !== request.originalBytes) throw new Error('Incorrect export progress');
      const damage = report.index.files[1].offset + 4;
      const corrupted = new File([file.slice(0, damage), new Uint8Array([0]), file.slice(damage + 1)], file.name);
      if (await inspectImport(corrupted).then(() => true, () => false)) throw new Error('Bad ROM accepted');
    }
    const bytes = async blob => new Uint8Array(await blob.arrayBuffer()).at(-1);
    return {
      count: (await storage.loadLibrary()).length,
      same: ids[0] === ids[2],
      revisions: await Promise.all(ids.map(async id => bytes(await storage.readBundleRom(id, 'set')))),
      global: await bytes(await storage.readRom('set')),
    };
  });
  expect(result).toEqual({ count: 2, same: true, revisions: [2, 3, 2], global: 1 });
});

test('malformed display data blocks complete export', async ({ page }) => {
  const problem = await page.evaluate(async () => {
    const { selectBundle } = await import('/src/lib/bundle/selection.ts');
    const { addTable } = await import('/src/lib/library.ts');
    const table = await addTable(new File(['fixture'], 'Media.vpx'), {
      meta: { rom: { status: 'none', alternates: [] } }, screenshot: null,
    }, undefined, new Blob(['media']));
    return (await selectBundle(table.id)).review.problem;
  });
  expect(problem).toContain('External media');
});

test('external scripts and music survive re-export and stay scoped to the edition', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const storage = await import('/src/lib/library.ts');
    const { selectBundle } = await import('/src/lib/bundle/selection.ts');
    const { exportBundle } = await import('/src/lib/bundle/transfer.ts');
    const { inspectImport } = await import('/src/lib/bundle/import.ts');
    const { scriptLibraries } = await import('/src/lib/tableCompanions.ts');
    const meta = { rom: { status: 'none', alternates: [] }, mediaKey: 'demo' };
    const loose = await storage.addTable(new File(['fixture'], 'Media.vpx'), { meta, screenshot: null },
      undefined, undefined, new Map([['Album/Track.mp3', new Blob(['sample'])]]),
      new Map([['Scripts/Local.vbs', new Blob(['Const Sample = 1'])]]));
    const { request } = await selectBundle(loose.id);
    const parts = [];
    const first = await exportBundle(request, new WritableStream({ write(chunk) { parts.push(chunk); } }));
    await storage.removeTable(loose.id);
    const file = new File(parts, 'Media.vpb');
    const { identity, view } = await inspectImport(file);
    const restored = await storage.addTable(file, { meta: { ...meta, bundleId: identity }, screenshot: null });
    const media = await storage.tableMedia(restored);
    const second = await exportBundle((await selectBundle(restored.id)).request, new WritableStream());
    return {
      scripts: JSON.parse(await scriptLibraries(media.originals)),
      music: await media.music.get('album/track.mp3').text(),
      projected: view.size < file.size,
      unchanged: JSON.stringify(first.index) === JSON.stringify(second.index),
    };
  });
  expect(result).toEqual({ scripts: { 'local.vbs': 'Const Sample = 1' }, music: 'sample', projected: true, unchanged: true });
});

test('large PCM tracks fit within bounded music imports', async ({ page }) => {
  const limits = await page.evaluate(async () => {
    const { checkMusicLimits } = await import('/src/lib/tableCompanions.ts');
    const accepts = (bytes: number, total: number, count: number) => {
      try { checkMusicLimits(bytes, total, count); return true; }
      catch { return false; }
    };
    return [
      accepts(67466314, 700 << 20, 13),
      accepts((80 << 20) + 1, 700 << 20, 13),
      accepts(10, (768 << 20) + 1, 13),
      accepts(10, 10000, 513),
    ];
  });
  expect(limits).toEqual([true, false, false, false]);
});

test('unsafe paths, truncated media and playback-only conversions fail validation', async ({ page }) => {
  const messages = await page.evaluate(async () => {
    const { mediaSources, openMedia } = await import('/src/lib/bundle/media.ts');
    const display = new Blob([new Uint8Array([25, 0, 1, 0, 0, 0]), 'Demo.UltraDMD/01.wmv.webm', 'X']);
    const manifest = new Blob([JSON.stringify({
      version: 1, display: false, files: [{ kind: 'music', path: 'clip.wav', size: 2 }],
    })]);
    const invalid = [
      mediaSources({ music: new Map([['../bad.mp3', new Blob(['X'])]]) }),
      openMedia(new Blob([manifest, 'X']), { files: [
        { path: 'media.json', role: 'media', offset: 0, stored_size: manifest.size },
        { path: 'companions.bin', role: 'media', offset: manifest.size, stored_size: 1 },
      ] }),
      mediaSources({ display }),
    ];
    return Promise.all(invalid.map(job => job.then(() => 'accepted', error => error.message)));
  });
  expect(messages).toEqual(['Invalid external media directory', 'Invalid external media directory',
    'Original video missing. Reimport the source table ZIP before exporting.']);
});

test('without temporary storage only small downloads can use the memory fallback', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { withTemporaryBundle } = await import('/src/lib/bundle/destination.ts');
    const { inspectBundle } = await import('/src/lib/bundle/transfer.ts');
    Object.defineProperty(navigator.storage, 'estimate', { value: async () => ({ quota: 1, usage: 1 }) });
    const small = { kind: 'export', sources: [{ path: 'small.vpx', blob: new Blob(['example']) }] };
    let name = '';
    const report = await withTemporaryBundle(small, async blob => {
      name = (await inspectBundle(blob)).index.files[0].path;
    });
    let started = false;
    const large = { kind: 'export', sources: [{ path: 'large.vpx', blob: new Blob([new Uint8Array(16 << 20)]) }] };
    const refused = await withTemporaryBundle(large, async () => {}, {
      onProgress() { started = true; },
    }).then(() => false, error => error.message.includes('Insufficient temporary storage'));
    return { name, temporary: report.temporaryBytes, refused, started };
  });
  expect(result).toEqual({ name: 'small.vpx', temporary: 0, refused: true, started: false });
});

test('an interrupted file write keeps the previous file intact', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { writeBundleFile } = await import('/src/lib/bundle/destination.ts');
    const root = await navigator.storage.getDirectory();
    const file = await root.getFileHandle('preserve.vpb', { create: true });
    const initial = await file.createWritable();
    await initial.write('original');
    await initial.close();
    try {
      const request = { kind: 'export', sources: [
        { path: 'table.vpx', blob: new Blob(['test']) },
        { path: 'game.zip', blob: new Blob(['invalid']) },
      ], romSet: 'game' };
      await writeBundleFile(request, file);
      throw new Error('Invalid ROM accepted');
    } catch (error) {
      return { message: error.message, content: await (await file.getFile()).text() };
    } finally {
      await root.removeEntry('preserve.vpb');
    }
  });
  expect(result.message).toContain('expected a nonempty ROM ZIP');
  expect(result.content).toBe('original');
});

test('bundle export streams IndexedDB sources, then reads just the selected ranges', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { addRom, addTable, readLibraryBlob, readRom } = await import('/src/lib/library.ts');
    const { inspectBundle, extractEntry } = await import('/src/lib/bundle/transfer.ts');
    const { withTemporaryBundle } = await import('/src/lib/bundle/destination.ts');
    const bytes = new Uint8Array(3 * 1024 * 1024 + 17);
    for (let i = 0; i < bytes.length; ++i) bytes[i] = i % 251;
    const table = await addTable(new File([bytes], 'Example.vpx'), {
      meta: { rom: { status: 'required', name: 'sample', alternates: [] } }, screenshot: null,
    });
    const rom = new File([new Uint8Array([80, 75, 3, 4]), bytes], 'sample.zip');
    await addRom(rom);
    const sources = [
      { path: table.fileName, blob: await readLibraryBlob(table.id) },
      { path: rom.name, blob: await readRom('sample') },
    ];
    let checked = 0;
    const report = await withTemporaryBundle({ kind: 'export', sources, romSet: 'sample' }, async file => {
      const { index, readBytes } = await inspectBundle(file);
      if (readBytes !== file.size - index.files.reduce((sum, f) => sum + f.stored_size, 0)) {
        throw new Error('Inspection touched payloads');
      }
      for (const entry of [1, 0]) {
        let offset = 0;
        const result = await extractEntry(file, entry, new WritableStream({
          async write(chunk) {
            const expected = new Uint8Array(await sources[entry].blob.slice(offset, offset + chunk.length).arrayBuffer());
            if (expected.length !== chunk.length || expected.some((b, i) => b !== chunk[i])) {
              throw new Error('Extraction changed the source');
            }
            offset += chunk.length;
          },
        }));
        if (result.readBytes !== readBytes + index.files[entry].stored_size || offset !== sources[entry].blob.size) {
          throw new Error('Entry read crossed its range');
        }
        checked++;
      }
    });
    return { ...report, checked };
  });
  expect(result.checked).toBe(2);
  expect(result.writtenBytes).toBe(result.temporaryBytes);
  expect(result.index.files.map(file => file.codec)).toEqual(['zstd', 'stored']);
  expect(result.index.firmware).toEqual({ status: 'embedded', set: 'sample' });
  expect(result.wasmBytes).toBeLessThan(32 << 20);
});

test('cancelling a write removes temporary output and a retry succeeds', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { withTemporaryBundle, temporaryStorage } = await import('/src/lib/bundle/destination.ts');
    const request = { kind: 'export', sources: [{ path: 'cancel.vpx', blob: new Blob([new Uint8Array(4 << 20)]) }] };
    const root = await navigator.storage.getDirectory();
    const controller = new AbortController();
    let cancelled = false;
    try {
      await withTemporaryBundle(request, async () => { throw new Error('Unexpected result'); }, {
        signal: controller.signal,
        onProgress(read) { if (read > 0) controller.abort(); },
      });
    } catch (error) {
      if (error.name !== 'AbortError') throw error;
      cancelled = true;
    }
    const retry = await withTemporaryBundle(request, async () => {});
    const leftovers = [];
    for await (const name of root.keys()) if (name.startsWith('bundle-')) leftovers.push(name);
    let rejected = false;
    try { temporaryStorage(128 << 20, 1024); } catch { rejected = true; }
    return { cancelled, leftovers, rejected, retry: retry.writtenBytes, small: temporaryStorage(1000) };
  });
  expect(result).toMatchObject({ cancelled: true, leftovers: [], rejected: true, small: 'memory' });
  expect(result.retry).toBeGreaterThan(0);
});

test('a corrupt entry aborts the destination instead of committing partial data', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { exportBundle, extractEntry } = await import('/src/lib/bundle/transfer.ts');
    const parts = [];
    const request = { kind: 'export', sources: [
      { path: 'game.vpx', blob: new Blob(['example']) },
      { path: 'launcher.jpg', blob: new Blob(['preview']) },
    ] };
    const result = await exportBundle(request, new WritableStream({ write(chunk) { parts.push(chunk); } }));
    const file = new Blob(parts);
    const offset = result.index.files[1].offset;
    const bad = new Blob([file.slice(0, offset), 'X', file.slice(offset + 1)]);
    let state = 'open';
    try {
      await extractEntry(bad, 1, new WritableStream({
        abort() { state = 'aborted'; },
        close() { state = 'closed'; },
      }));
    } catch (e) {
      return { state, message: e.message };
    }
  });
  expect(result?.state).toBe('aborted');
  expect(result?.message).toContain('checksum mismatch');
});
