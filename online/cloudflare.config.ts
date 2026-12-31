import { bindings, defineConfig, triggers } from 'cf/config';
import { env } from 'node:process';

const databaseId = env.VPW_D1_ID;
if (!databaseId || !/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(databaseId)) {
  throw new Error('Set VPW_D1_ID to the existing vpw-accounts database UUID.');
}

const sender = 'login@mail.webpinball.com';

export default defineConfig({
  worker: {
    name: 'vpw-accounts',
    entrypoint: './src/index.ts',
    compatibilityDate: '2026-11-01',
    compatibilityFlags: ['nodejs_compat'],
    workersDev: false,
    previewUrls: false,
    triggers: [triggers.scheduled({ schedule: '15 * * * *' })],
    env: {
      DB: bindings.d1({ id: databaseId, name: 'vpw-accounts' }),
      EMAIL: bindings.sendEmail({ allowedSenderAddresses: [sender] }),
      REQUESTS: bindings.rateLimit({ namespace: '2401', simple: { limit: 90, period: 60 } }),
      PLAYER_ORIGIN: bindings.text('https://webpinball.com'),
      SENDER: bindings.text(sender),
      BETTER_AUTH_SECRET: bindings.secret(),
      GOOGLE_CLIENT_ID: bindings.secret(),
      GOOGLE_CLIENT_SECRET: bindings.secret(),
    },
  },
});
