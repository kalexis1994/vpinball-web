import { expect, test } from '@playwright/test';
import { playableRom } from '../src/lib/romCompatibility';

test('two reviewed editions with identical file names and sizes keep separate profiles', async ({ page }) => {
  await page.goto('/');
  const count = await page.evaluate(async () => {
    const { addTable, loadLibrary } = await import('/src/lib/library.ts');
    for (const reviewedEdition of ['a', 'b', 'a']) {
      await addTable(new File(['same size'], 'Table.vpx'), {
        meta: { reviewedEdition, rom: { status: 'none', alternates: [] } }, screenshot: null,
      });
    }
    return (await loadLibrary()).length;
  });
  expect(count).toBe(2);
});

test('DirectB2S can arrive after its table and follows the lifetime of that edition', async ({ page }) => {
  await page.goto('/');
  const result = await page.evaluate(async () => {
    const storage = await import('/src/lib/library.ts');
    const { planImport, applyPlan } = await import('/src/lib/ingest.ts');
    const table = await storage.addTable(new File(['test'], 'Reels.vpx'), {
      meta: { rom: { name: null, status: 'none', alternates: [] } }, screenshot: null,
    });
    const plan = await planImport([new File(['<DirectB2SData/>'], 'reels.directB2S')]);
    const errors = await applyPlan(plan, {
      table: async () => { throw new Error('Unexpected table'); },
      rom: async () => { throw new Error('Unexpected ROM'); },
      backglass: storage.storeBackglass,
    });
    const data = new TextDecoder().decode(await storage.readBackglass(table.id));
    const other = await planImport([new File(['mismatch'], 'Reels Mod.directb2s')]);
    await storage.removeTable(table.id);
    return {
      data, errors, missing: other.empty && other.errors.length === 1,
      deleted: !await storage.readBackglass(table.id),
    };
  });
  expect(result).toEqual({ data: '<DirectB2SData/>', errors: [], missing: true, deleted: true });
});

for (const [requested, parent] of [['primus_103', 'primus_104'], ['pabst_101', 'pabst_102']]) {
  test(requested + ' uses the compatible parent only when the requested firmware is absent', () => {
    const rom = { status: 'required' as const, name: requested, zip: requested + '.zip', alternates: [] };
    const available = new Set([parent]);
    expect(playableRom(rom, available)).toMatchObject({
      name: parent, zip: parent + '.zip', alternates: [requested],
    });
    expect(playableRom({ ...rom, embedded: true }, available).name).toBe(requested);
    available.add(requested);
    expect(playableRom(rom, available)).toBe(rom);
  });
}

test('a failed WASM download rejects all imports and the next import reaches the parser', async ({ page, context }) => {
  await page.goto('/');
  const wasm = (url: URL) => url.pathname.endsWith('.wasm') && !url.searchParams.has('url') && !url.searchParams.has('import');
  await context.route(wasm, route => route.fulfill({ status: 200, contentType: 'application/wasm', body: 'broken wasm' }));
  const parse = () => page.evaluate(async () => {
    const { parseTable } = await import('/src/lib/library.ts');
    const results = await Promise.allSettled([parseTable(new ArrayBuffer(8)), parseTable(new ArrayBuffer(8))]);
    return results.map(result => result.status === 'rejected' ? String(result.reason) : 'unexpected success');
  });
  for (const error of await parse()) expect(error).toMatch(/WebAssembly|magic word/i);
  await context.unroute(wasm);
  for (const error of await parse()) {
    expect(error).toMatch(/Error:/);
    expect(error).not.toMatch(/WebAssembly|magic word/i);
  }
});

test('a crashed reader rejects pending requests and a fresh reader can start', async ({ page, context }) => {
  const worker = (url: URL) => url.pathname.endsWith('/parse.worker.ts') && url.searchParams.has('worker_file');
  await context.route(worker, route => route.fulfill({ contentType: 'text/javascript', body: 'throw new Error("reader startup failed")' }));
  await page.goto('/');
  const attempt = () => page.evaluate(async () => {
    const { parseTable } = await import('/src/lib/library.ts');
    const results = await Promise.allSettled([parseTable(new ArrayBuffer(8)), parseTable(new ArrayBuffer(8))]);
    return results.map(r => r.status === 'rejected' ? String(r.reason) : 'unexpected success');
  });
  for (const message of await attempt()) expect(message).toContain('reader startup failed');
  await context.unroute(worker);
  for (const message of await attempt()) {
    expect(message).toContain('Error:');
    expect(message).not.toContain('reader startup failed');
  }
});

test('a standalone firmware ZIP stays file-backed during import', async ({ page }) => {
  await page.goto('/');
  const result = await page.evaluate(async () => {
    const { planImport } = await import('/src/lib/ingest.ts');
    const { addRom, readRom } = await import('/src/lib/library.ts');
    const emptyZip = new Uint8Array(22);
    emptyZip.set([0x50, 0x4b, 5, 6]);
    const firmware = new File([emptyZip], 'example.zip');
    const plan = await planImport([firmware]);
    const [{ file }] = plan.roms;
    await addRom(file);
    const stored = await readRom('EXAMPLE');
    return { original: file === firmware, blob: stored instanceof Blob, size: stored?.size };
  });
  expect(result).toEqual({ original: true, blob: true, size: 22 });
});

test('stored WPC firmware is labelled available and unsupported before launch', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async () => {
    const { addTable, addRom } = await import('/src/lib/library.ts');
    await addTable(new File([], 'example.vpx'), { screenshot: null, meta: {
      tableName: 'Twilight Zone', rom: { name: 'TZ_92', zip: 'TZ_92.zip', status: 'required', alternates: [] },
    } });
    await addRom(new File([], 'tz_92.zip'));
  });
  await page.reload();
  await expect(page.getByText(/available · WPC unsupported/)).toBeVisible();
});
