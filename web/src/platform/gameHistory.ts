import { getHost } from '../lib/host';
import { displayName, type TableEntry } from '../lib/types';

const endpoint = '/api/player/games';
type Game = { durationMs: number; outcome: 'finished' | 'quit' | 'session'; score: number | null };

async function tableKey(table: TableEntry) {
  const identity = table.bundleId ?? table.reviewedEdition ?? table.id;
  const bytes = new TextEncoder().encode(identity);
  const hash = await crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, '0')).join('');
}

/** Only the signed-in account that opened this table can receive its results. */
export class GameHistory {
  private pending: Promise<void> = Promise.resolve();

  private constructor(private owner: string, private table: string, private title: string) {}

  static async open(table: TableEntry) {
    try {
      const response = await fetch(endpoint + '?view=owner', {
        cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(3000),
      });
      if (!response.ok) return;
      const { owner } = await response.json();
      if (typeof owner !== 'string' || !owner) return;
      const title = displayName(table).replace(/[\x00-\x1f]/g, ' ').trim().slice(0, 100) || 'Untitled';
      return new GameHistory(owner, await tableKey(table), title);
    } catch {
      // Local play must remain available without the account service.
      return;
    }
  }

  async start() {
    await (await getHost()).call('trackGames');
  }

  async collect(exiting = false) {
    const raw = await (await getHost()).call<string | undefined>('takeGames', [exiting]);
    if (raw) {
      for (const game of JSON.parse(raw) as Game[]) {
        this.pending = this.pending.then(() => this.save(game)).catch(() => {
          console.warn('Could not save this game to the player history');
        });
      }
    }
    if (exiting) await this.pending;
  }

  private async save(game: Game) {
    const { owner, table, title } = this;
    const score = Number.isSafeInteger(game.score) ? game.score : null;
    const body = JSON.stringify({ ...game, score, owner, table, title, id: crypto.randomUUID() });
    for (let attempt = 0; attempt < 2; attempt++) {
      const response = await fetch(endpoint, {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body,
        redirect: 'error', signal: AbortSignal.timeout(3000), keepalive: true,
      }).catch(() => null);
      if (response?.ok) return;
      if (response && response.status < 500) break;
    }
    throw new Error('Game history unavailable');
  }
}
