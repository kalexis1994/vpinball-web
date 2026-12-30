import { defineConfig } from '@playwright/test';

const preview = process.env.VPW_TEST_PREVIEW === '1';
const origin = 'http://127.0.0.1:4187';
const baseURL = preview ? origin + (process.env.VPW_BASE ?? '/') : origin;

export default defineConfig({
  testDir: './tests',
  testMatch: preview ? ['**/first-install.spec.ts', '**/bundle-roundtrip.spec.ts', '**/bundle-media.spec.ts'] : '**/*.spec.ts',
  testIgnore: preview ? [] : '**/first-install.spec.ts',
  outputDir: '../target/browser-tests',
  use: {
    baseURL,
    channel: process.env.VPW_BROWSER_CHANNEL,
  },
  webServer: {
    command: `npm run ${preview ? 'preview' : 'dev'} -- --host 127.0.0.1 --port 4187 --strictPort`,
    url: baseURL,
  },
});
