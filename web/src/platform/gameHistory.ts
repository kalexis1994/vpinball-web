import { getHost } from '../lib/host';
import { displayName, type TableEntry } from '../lib/types';

const endpoint = '/api/player/games';
type Game = { durationMs: number; outcome: 'finished' | 'quit' | 'session'; score: number | null; replay?: unknown };

async function submitReplay(submission: object) {
  const body = JSON.stringify(submission);
  for (const delayMs of [0, 2000, 8000]) {
    if (delayMs) await new Promise(resolve => setTimeout(resolve, delayMs));
    const result = await fetch('/api/rankings', {
      method: 'POST', redirect: 'error', headers: { 'Content-Type': 'application/json' },
      body, signal: AbortSignal.timeout(370_000),
    });
    // Only an unavailable verifier explicitly releases its claim on the ticket.
    if (result.status === 503) continue;
    if (!result.ok) console.warn('Ranked game was not verified', result.status);
    return;
  }
  throw new Error('Verifier unavailable');
}

async function tableKey(table: TableEntry) {
  const identity = table.bundleId ?? table.reviewedEdition ?? table.id;
  const bytes = new TextEncoder().encode(identity);
  const hash = await crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, '0')).join('');
}

/** Only the signed-in account that opened this table can receive its results. */
export class GameHistory {
  private pending: Promise<void> = Promise.resolve();
  challenge?: { ticket: string; seed: number };

  private constructor(private owner: string, private table: string, private title: string) {}

  static async open(table: TableEntry, ranked = false) {
    try {
      const response = await fetch(endpoint + '?view=owner', {
        cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(3000),
      });
      if (!response.ok) return;
      const { owner } = await response.json();
      if (typeof owner !== 'string' || !owner) return;
      const title = displayName(table).replace(/[\x00-\x1f]/g, ' ').trim().slice(0, 100) || 'Untitled';
      const history = new GameHistory(owner, await tableKey(table), title);
      if (ranked) {
        const response = await fetch('/api/rankings', {
          method: 'POST', redirect: 'error', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ action: 'start', table: table.bundleId }), signal: AbortSignal.timeout(5000),
        });
        if (!response.ok) return;
        history.challenge = await response.json();
      }
      return history;
    } catch {
      // Local play must remain available without the account service.
      return;
    }
  }

  async start() {
    if (!this.challenge) await (await getHost()).call('trackGames');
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
    const { replay, durationMs, outcome } = game;
    if (this.challenge && replay && score && outcome === 'finished') {
      // Verification may outlive the table. Never stall rendering or Quit on a replay.
      const submission = { action: 'submit', ticket: this.challenge.ticket, score, durationMs, replay };
      void submitReplay(submission).catch(() => console.warn('Ranked game verification unavailable'));
    }
    const body = JSON.stringify({ durationMs, outcome, score, owner, table, title, id: crypto.randomUUID() });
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
