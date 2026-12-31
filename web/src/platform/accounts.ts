import type { Dispatch } from './surface';
import type { TableEntry } from '../lib/types';

type Stage = 'email' | 'code' | 'nickname' | 'player' | 'statistics' | 'rankings' | 'competition'
  | 'publicProfile' | 'unavailable';
type Content = { statistics?: ResponseData; rankings?: object; competition?: object; publicProfile?: object };
type ResponseData = {
  signedIn?: boolean; nickname?: string; badge?: string; joined?: string; google?: boolean; url?: string;
  tables?: { table: string; title: string }[];
  latest?: string | null;
};

export class Accounts {
  private active?: AbortController;
  private stage: Stage = 'email';
  private email = '';
  private google = false;
  private profile = { nickname: '', badge: '', joined: '' };

  constructor(private send: Dispatch, private tables: () => TableEntry[]) {}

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
    const competition = /^competition:(\d+)(?::([a-f0-9]{64}):(personal|ranked):(\d+))?$/.exec(action);
    const rankings = /^(?:rankings|period):(\d+)(?::(all|month|week))?(?::prev)?$/.exec(action);
    const edition = /^edition:([a-f0-9]{64})(?::(all|month|week))?$/.exec(action);
    const visitor = /^public:([A-Za-z0-9_]{3,20}):(\d+):([a-f0-9]{64}):(all|month|week)$/.exec(action);
    if (badge && (this.stage !== 'player' || badge === this.profile.badge)) return;
    const job = new AbortController();
    this.active = job;
    const timeout = window.setTimeout(() => job.abort(), 15000);
    const display = async (stage: Stage, error = '', content?: Content) => {
      if (this.active !== job) return;
      this.stage = stage;
      await this.send('account', { stage, error, google: this.google, ...this.profile, ...content });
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
      if (visitor) {
        const [, nickname, page, sourceEdition, sourcePeriod] = visitor;
        const params = new URLSearchParams({ view: 'player', nickname, page });
        const data = await call('rankings?' + params);
        return await display('publicProfile', '', { publicProfile: { ...data, sourceEdition, sourcePeriod } });
      }
      if (rankings || edition) {
        const { tables } = await call('rankings');
        if (!tables?.length) throw 503;
        const local = new Map(this.tables().map(t => [t.bundleId, t.id]));
        tables.sort((a, b) => Number(local.has(b.table)) - Number(local.has(a.table)));
        const index = edition ? tables.findIndex(t => t.table === edition[1]) : Number(rankings![1]) % tables.length;
        if (index < 0) throw 503;
        const { table, title } = tables[index];
        const period = edition?.[2] ?? rankings?.[2] ?? 'all';
        const board = await call('rankings?table=' + encodeURIComponent(table) + '&period=' + period);
        return await display('rankings', '', { rankings: {
          ...board, latest: board.latest ?? '', edition: table, title, index, count: tables.length, localId: local.get(table) ?? '',
        } });
      }
      if (competition) {
        const [, listPage, identity, mode, scorePage] = competition;
        const params = new URLSearchParams({ view: 'competition', page: scorePage ?? listPage });
        if (identity) {
          params.set('identity', identity);
          params.set('mode', mode);
        }
        const data = await call('player/games?' + params);
        return await display('competition', '', { competition: { ...data, listPage: Number(listPage) } });
      }
      if (stats) {
        const data = await call(`player/games?view=${stats[1]}&page=${stats[2]}`);
        return await display('statistics', '', { statistics: data });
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
      else if (visitor) await display('publicProfile', 'Player profile unavailable.', {
        publicProfile: { sourceEdition: visitor[3], sourcePeriod: visitor[4] },
      });
      else if (rankings || edition || competition) await display('player', 'Rankings unavailable. Try again later.');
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
