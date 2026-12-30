// Opt-in Chrome benchmark. Sample both JS isolates independently of WASM memory.
import { test, expect, type Page } from '@playwright/test';
import { createReadStream, mkdirSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

const output = resolve('../target/bundle-memory');
const MiB = 1024 * 1024;

async function digest(path: string) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest('hex');
}

async function sampleHeaps(page: Page) {
  const frontend = await page.context().newCDPSession(page);
  const browser = await page.context().browser()!.newBrowserCDPSession();
  const baseline = await frontend.send('Runtime.getHeapUsage');
  let pagePeak = baseline.usedSize;
  let pageBackingPeak = baseline.backingStorageSize;
  let workerPeak = 0;
  let workerBackingPeak = 0;
  let samples = 0;
  let sessionId: string | undefined;
  browser.on('Target.receivedMessageFromTarget', event => {
    if (event.sessionId !== sessionId) return;
    const usage = JSON.parse(event.message).result;
    if (!usage?.usedSize) return;
    workerPeak = Math.max(workerPeak, usage.usedSize);
    workerBackingPeak = Math.max(workerBackingPeak, usage.backingStorageSize ?? 0);
    samples++;
  });
  let busy = false;
  const timer = setInterval(async () => {
    if (busy) return;
    busy = true;
    try {
      if (!sessionId) {
        const targets = await browser.send('Target.getTargets');
        const worker = targets.targetInfos.find(t => t.type === 'worker' && t.url.includes('transfer.worker'));
        if (!worker) return;
        sessionId = (await browser.send('Target.attachToTarget', { targetId: worker.targetId })).sessionId;
      }
      await browser.send('Target.sendMessageToTarget', {
        sessionId, message: JSON.stringify({ id: samples + 1, method: 'Runtime.getHeapUsage' }),
      });
      const main = await frontend.send('Runtime.getHeapUsage');
      pagePeak = Math.max(pagePeak, main.usedSize);
      pageBackingPeak = Math.max(pageBackingPeak, main.backingStorageSize);
    } catch {
      // The one-shot worker can disappear during a sample.
    } finally { busy = false; }
  }, 20);
  return async () => {
    clearInterval(timer);
    await browser.detach();
    await frontend.detach();
    return { samples, workerPeak, workerBackingPeak, pagePeak, pageBaseline: baseline.usedSize,
      pageBackingPeak, pageBackingBaseline: baseline.backingStorageSize };
  };
}

const cases = [
  { label: 'small', size: 4 * MiB },
  { label: 'tna-size', size: 388145050 },
  { label: 'nirvana-size', size: 1770700159 },
  { label: 'real', size: 0 },
];

for (const { label, size } of cases) {
  test('VPB memory ' + label, async ({ page, browser }) => {
    test.skip(process.env.VPW_BUNDLE_MEMORY !== '1', 'Opt in to large disk writes with VPW_BUNDLE_MEMORY=1.');
    test.setTimeout(360000);
    const table = process.env.VPW_PRIMUS_TABLE;
    const rom = process.env.VPW_PRIMUS_104;
    test.skip(!size && (!table || !rom), 'Provide a loose table and its firmware.');
    await page.goto('/src/lib/library.ts');
    if (!size) {
      await page.evaluate(() => {
        const input = document.createElement('input');
        input.type = 'file';
        input.multiple = true;
        document.body.appendChild(input);
      });
      await page.locator('input').setInputFiles([table!, rom!]);
    }
    await page.evaluate(async size => {
      const { addRom, addTable, readLibraryBlob, readRom } = await import('/src/lib/library.ts');
      const input = document.querySelector('input')?.files;
      const block = new Uint8Array(1 << 20);
      for (let i = 0; i < block.length; i++) block[i] = i % 251;
      block.set([80, 75, 3, 4]);
      const unit = new Blob([block]);
      const table = input?.[0] ?? new File(Array(8).fill(unit), 'fixture.vpx');
      const rom = input?.[1] ?? new File([
        ...Array(Math.floor(size / unit.size)).fill(unit), unit.slice(0, size % unit.size),
      ], 'fixture.zip');
      const romSet = await addRom(rom);
      const entry = await addTable(table, {
        meta: { rom: { name: romSet, status: 'required', alternates: [] } }, screenshot: null,
      });
      window.request = { kind: 'export', romSet, sources: [
        { path: table.name, blob: await readLibraryBlob(entry.id) },
        { path: rom.name, blob: await readRom(romSet) },
      ] };
      window.destination = await import('/src/lib/bundle/destination.ts');
    }, size);

    mkdirSync(output, { recursive: true });
    const downloadPath = !size && page.waitForEvent('download').then(async download => {
      try { return await download.path(); }
      finally { await page.evaluate(() => window.finishDownload()); }
    });
    const stop = await sampleHeaps(page);
    const report = await page.evaluate(async real => {
      const { withTemporaryBundle } = window.destination;
      return withTemporaryBundle(window.request, async file => {
        if (!real) return;
        const a = document.createElement('a');
        a.download = 'real.vpb';
        a.href = URL.createObjectURL(file);
        a.click();
        await new Promise(resolve => { window.finishDownload = resolve; });
        URL.revokeObjectURL(a.href);
      });
    }, !size).catch(async error => { await stop(); throw error; });
    const metrics = await stop();
    if (downloadPath) {
      const path = await downloadPath;
      const cli = resolve('../target/release/vpw-package' + (process.platform === 'win32' ? '.exe' : ''));
      execFileSync(cli, ['verify', path]);
      expect(report.index.files.map(file => file.sha256)).toEqual([await digest(table!), await digest(rom!)]);
    }
    const row = { label, chrome: browser.version(), ...metrics, ...report };
    console.log(JSON.stringify(row));
    writeFileSync(resolve(output, label + '.json'), JSON.stringify(row, null, 2));
    expect(report.peakChunkBytes).toBeLessThanOrEqual(2 * MiB);
    expect(report.wasmBytes).toBeLessThan(32 * MiB);
    expect(report.writtenBytes).toBe(report.temporaryBytes);
    expect(metrics.samples).toBeGreaterThan(0);
    expect(metrics.workerPeak).toBeLessThan(32 * MiB);
    expect(metrics.workerBackingPeak).toBeLessThan(96 * MiB);
    expect(metrics.pageBackingPeak - metrics.pageBackingBaseline).toBeLessThan(96 * MiB);
    expect(metrics.pagePeak - metrics.pageBaseline).toBeLessThan(32 * MiB);
  });
}
