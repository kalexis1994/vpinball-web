import { expect, type Page, type Request } from '@playwright/test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Navigating away from the home screen cancels its temporary preview worker.
// Only accept this cancellation in runs that require a completed offline
// preview AND a running game. Missing cached assets remain test failures.
export function cancelledPreview(request: Request) {
  return !!process.env.VPW_CABINET_SHOTS && process.env.VPW_BUNDLE_PLAY === '1'
    && request.failure()?.errorText === 'net::ERR_ABORTED'
    && /\/assets\/(preview\.worker-[\w-]+\.js|vpw_player_bg-[\w-]+\.wasm)$/.test(new URL(request.url()).pathname);
}

// Wait for the actual baked JPEG before pressing Play. Launching immediately
// terminates the preview worker, including any pending WASM fetch.
export async function capturePreview(page: Page, directory: string, name: string) {
  mkdirSync(directory, { recursive: true });
  const read = () => page.evaluate(async checkGlass => {
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('vpinball-web');
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    try {
      const request = db.transaction('thumbs').objectStore('thumbs')
        .openCursor(IDBKeyRange.bound('launcher-v4:', 'launcher-v4:~'));
      const blob = await new Promise<Blob | undefined>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result?.value);
        request.onerror = () => reject(request.error);
      });
      if (!blob) return;
      const image = await createImageBitmap(blob);
      const { width, height } = image;
      let visiblePixels = 0;
      if (checkGlass) {
        // Sample only the interior of the glass in the fixed 960x540
        // launcher camera. The desktop mask used to be black here.
        const context = new OffscreenCanvas(75, 34).getContext('2d')!;
        context.drawImage(image, 275, 94, 75, 34, 0, 0, 75, 34);
        const pixels = context.getImageData(0, 0, 75, 34).data;
        for (let i = 0; i < pixels.length; i += 4) {
          if (Math.max(pixels[i], pixels[i + 1], pixels[i + 2]) > 36) visiblePixels++;
        }
      }
      image.close();
      const data = await new Promise<string>(resolve => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(',')[1]);
        reader.readAsDataURL(blob);
      });
      return { width, height, data, visiblePixels };
    } finally { db.close(); }
  }, name === 'got');
  let data = '';
  await expect.poll(async () => {
    const picture = await read();
    if (!picture) return null;
    if (name === 'got') expect(picture.visiblePixels).toBeGreaterThan(400);
    data = picture.data;
    return [picture.width, picture.height];
  }, { intervals: [400, 800, 1200], timeout: 120000 }).toEqual([960, 540]);
  writeFileSync(join(directory, name + '.jpg'), Buffer.from(data, 'base64'));
}
