import type { Dispatch } from './surface';

type Stage = 'email' | 'code' | 'nickname' | 'player' | 'statistics' | 'unavailable';
type ResponseData = {
  signedIn?: boolean; nickname?: string; badge?: string; joined?: string; google?: boolean; url?: string;
};

export class Accounts {
  private active?: AbortController;
  private stage: Stage = 'email';
  private email = '';
  private google = false;
  private profile = { nickname: '', badge: '', joined: '' };

  constructor(private send: Dispatch) {}

  close() {
    this.active?.abort();
    this.active = undefined;
    this.email = '';
    this.profile = { nickname: '', badge: '', joined: '' };
    this.google = false;
  }

  async execute(action: string, input: string, redirectedError = false) {
    if (this.active) return;
    const badge = action.startsWith('badge:') ? action.slice(6) : '';
    const stats = /^games:(history|records):(\d+)$/.exec(action);
    if (badge && (this.stage !== 'player' || badge === this.profile.badge)) return;
    const job = new AbortController();
    this.active = job;
    const timeout = window.setTimeout(() => job.abort(), 15000);
    const display = async (stage: Stage, error = '', statistics?: ResponseData) => {
      if (this.active !== job) return;
      this.stage = stage;
      await this.send('account', { stage, error, google: this.google, ...this.profile, statistics });
    };
    const call = async (path: string, body?: object) => {
      const response = await fetch('/api/' + path, {
        method: body ? 'POST' : 'GET',
        headers: body ? { 'Content-Type': 'application/json' } : {},
        body: body ? JSON.stringify(body) : undefined,
        credentials: 'same-origin', cache: 'no-store', redirect: 'error', signal: job.signal,
      });
      if (!response.ok && !(path === 'player' && !body && response.status === 401)) {
        throw response.status;
      }
      return await response.json() as ResponseData;
    };
    try {
      if (!badge) await this.send('account', { stage: 'loading' });
      if (this.active !== job) return;
      if (stats) {
        const data = await call(`player/games?view=${stats[1]}&page=${stats[2]}`);
        return await display('statistics', '', data);
      }
      if (action === 'email') return await display('email');
      if (action === 'send') {
        this.email = input.trim();
        await call('auth/email-otp/send-verification-otp', { email: this.email });
        return await display('code');
      }
      if (action === 'google') {
        const { url } = await call('auth/sign-in/social', {});
        if (!url || new URL(url).origin !== 'https://accounts.google.com') throw 503;
        if (this.active === job) location.assign(url);
        return;
      }
      if (action === 'verify') await call('auth/sign-in/email-otp', { email: this.email, otp: input.trim() });
      if (action === 'logout') await call('auth/sign-out', {});
      const result = badge ? await call('player/badge', { badge })
        : await call('player', action === 'claim' ? { nickname: input.trim() } : undefined);
      if (this.active !== job) return;
      this.email = '';
      this.profile = { nickname: result.nickname ?? '', badge: result.badge ?? '', joined: result.joined ?? '' };
      this.google = result.google === true;
      if (!result.signedIn) return await display('email', redirectedError ? 'Google sign-in failed. Try email.' : '');
      await display(this.profile.nickname ? 'player' : 'nickname');
    } catch (status) {
      if (status === 401) await display('email', 'Session expired. Sign in again.');
      else if (status === 429) await display(this.stage, 'Please wait a minute and try again.');
      else if (badge) await display('player', 'Could not save badge. Try again.');
      else if (status === 409) await display('nickname', 'Nickname unavailable.');
      else if (status === 400) await display(this.stage, action === 'verify' ? 'Invalid or expired code.'
        : action === 'claim' ? 'Choose a different nickname.' : 'Check your email address.');
      else await display('unavailable');
    } finally {
      window.clearTimeout(timeout);
      if (this.active === job) this.active = undefined;
    }
  }
}
