import { expect, test } from '@playwright/test';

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
  await page.getByRole('button', { name: /^Play/i }).click();
  await expect(page.getByText(/available · WPC unsupported/)).toBeVisible();
});
