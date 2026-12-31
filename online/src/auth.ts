import { betterAuth } from 'better-auth';
import { emailOTP } from 'better-auth/plugins/email-otp';

export interface Bindings {
  DB: D1Database;
  REPLAY_JOBS?: Queue<string>;
  REPLAY_ORIGIN?: string;
  REPLAY_TOKEN?: string;
  EMAIL: SendEmail;
  REQUESTS: RateLimit;
  PLAYER_ORIGIN: string;
  SENDER: string;
  BETTER_AUTH_SECRET: string;
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_CLIENT_SECRET?: string;
}

export function googleEnabled(env: Bindings) {
  return !!(env.GOOGLE_CLIENT_ID && env.GOOGLE_CLIENT_SECRET);
}

// Short numeric codes need a server-held key even when the database leaks.
export async function digest(secret: string, purpose: string, value: string) {
  const bytes = new TextEncoder();
  const key = await crypto.subtle.importKey('raw', bytes.encode(secret),
    { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const signature = await crypto.subtle.sign('HMAC', key, bytes.encode(purpose + ':' + value));
  return btoa(String.fromCharCode(...new Uint8Array(signature)));
}

export function accounts(env: Bindings) {
  const origin = new URL(env.PLAYER_ORIGIN);
  const secure = origin.protocol === 'https:';
  if ((!secure && origin.hostname !== '127.0.0.1') || origin.origin !== env.PLAYER_ORIGIN ||
      !env.BETTER_AUTH_SECRET || env.BETTER_AUTH_SECRET.length < 32) {
    throw new Error('Invalid account service configuration');
  }
  return betterAuth({
    appName: 'webpinball',
    baseURL: origin.origin,
    secret: env.BETTER_AUTH_SECRET,
    database: env.DB,
    trustedOrigins: [origin.origin],
    logger: { disabled: true },
    advanced: {
      useSecureCookies: secure,
      cookiePrefix: 'vpw',
      defaultCookieAttributes: { httpOnly: true, sameSite: 'lax', path: '/' },
      ipAddress: { ipAddressHeaders: ['cf-connecting-ip'] },
    },
    session: { expiresIn: 7 * 86400, disableSessionRefresh: true },
    verification: { storeIdentifier: 'hashed' },
    account: {
      accountLinking: { disableImplicitLinking: true },
      updateAccountOnSignIn: false,
      encryptOAuthTokens: true,
    },
    databaseHooks: {
      account: { create: { before: async account => ({ data: {
        ...account, accessToken: null, refreshToken: null, idToken: null,
      } }) } },
      session: { create: { before: async session => ({ data: {
        ...session, ipAddress: null, userAgent: null,
      } }) } },
    },
    socialProviders: googleEnabled(env) ? {
      google: {
        clientId: env.GOOGLE_CLIENT_ID!,
        clientSecret: env.GOOGLE_CLIENT_SECRET!,
        // The player chooses a nickname. We don't need the Google profile or offline access.
        disableDefaultScope: true,
        scope: ['openid', 'email'],
        includeGrantedScopes: false,
        accessType: 'online',
        mapProfileToUser(profile) {
          // A third-party address verified long ago can have a new owner.
          // Require a fresh inbox code when Google does not host the address.
          if (!profile.email_verified || (!profile.hd && !profile.email.toLowerCase().endsWith('@gmail.com'))) {
            throw new Error('Use email verification');
          }
          return { name: 'Player', image: undefined };
        },
      },
    } : {},
    rateLimit: {
      enabled: true, storage: 'database', window: 60, max: 30,
      customRules: {
        '/email-otp/send-verification-otp': { window: 60, max: 5 },
        '/sign-in/email-otp': { window: 60, max: 10 },
      },
    },
    plugins: [emailOTP({
      otpLength: 8,
      expiresIn: 300,
      allowedAttempts: 3,
      storeOTP: { hash: code => digest(env.BETTER_AUTH_SECRET, 'login-code', code) },
      async sendVerificationOTP({ email, otp, type }) {
        if (type !== 'sign-in') throw new Error('Unsupported verification');
        await env.EMAIL.send({
          from: env.SENDER, to: email, subject: 'Your webpinball sign-in code',
          text: 'Your webpinball code is ' + otp +
            '. It expires in five minutes. Never share this code. If you did not request it, ignore this email.',
        });
      },
    })],
  });
}
