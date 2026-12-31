import { defineConfig } from '@playwright/test';

const preview = process.env.VPW_TEST_PREVIEW === '1';
const port = Number(process.env.VPW_TEST_PORT ?? 4187);
const origin = `http://127.0.0.1:${port}`;
const baseURL = preview ? origin + (process.env.VPW_BASE ?? '/') : origin;

export default defineConfig({
  testDir: './tests',
  testMatch: preview ? ['**/first-install.spec.ts', '**/bundle-roundtrip.spec.ts', '**/bundle-media.spec.ts', '**/migrated-library.spec.ts'] : '**/*.spec.ts',
  testIgnore: preview ? [] : '**/first-install.spec.ts',
  outputDir: '../target/browser-tests',
  use: {
    baseURL,
    channel: process.env.VPW_BROWSER_CHANNEL,
  },
  webServer: {
    // Google and the local account Worker require the exact registered origin.
    reuseExistingServer: !preview && port === 8091 && process.env.VITE_ONLINE === 'true',
    command: `npm run ${preview ? 'preview' : 'dev'} -- --host 127.0.0.1 --port ${port} --strictPort`,
    url: baseURL,
  },
});
