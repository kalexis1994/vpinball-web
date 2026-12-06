import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  outputDir: '../target/browser-tests',
  use: {
    baseURL: 'http://127.0.0.1:4187',
    channel: process.env.VPW_BROWSER_CHANNEL,
  },
  webServer: {
    command: 'npm run dev -- --host 127.0.0.1 --port 4187 --strictPort',
    url: 'http://127.0.0.1:4187',
  },
});
