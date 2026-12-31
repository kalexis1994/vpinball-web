import type { TableEntry } from '../lib/types';
import { tableKey } from './gameHistory';
import type { Dispatch } from './surface';

interface Summary {
  editions: string[];
  scores: { edition: string; place: number | null; score: number | null; pending: number }[];
  records: { identity: string; best: number }[];
}

async function matchLibrary(summary: Summary, tables: TableEntry[]) {
  const editions = new Set(summary.editions);
  const scores = new Map(summary.scores.map(row => [row.edition, row]));
  const records = new Map(summary.records.map(row => [row.identity, row.best]));
  const cards = new Map();
  let pending = false;
  for (const table of tables) {
    const edition = table.bundleId && editions.has(table.bundleId) ? table.bundleId : undefined;
    const rank = edition ? scores.get(edition) : undefined;
    const personal = records.size ? records.get(await tableKey(table)) : undefined;
    const best = Math.max(personal ?? 0, rank?.score ?? 0) || null;
    if (!edition && !best) continue;
    pending ||= !!rank?.pending;
    cards.set(table.id, { edition, best, place: rank?.place, pending: !!rank?.pending });
  }
  return { standings: Object.fromEntries(cards), pending };
}

/** Keep account results in memory for the current gallery visit only. */
export class CardStandings {
  private job?: AbortController;
  private timer?: number;
  private previous = '{}';

  constructor(private send: Dispatch, private tables: () => TableEntry[]) {}

  stop() {
    this.job?.abort();
    window.clearTimeout(this.timer);
    this.previous = '{}';
  }

  async refresh(reset = false) {
    this.job?.abort();
    window.clearTimeout(this.timer);
    if (reset) this.previous = '{}';
    const tables = this.tables();
    if (!tables.length || document.hidden) return;
    const job = new AbortController();
    this.job = job;
    let standings = {};
    let pending = false;
    try {
      const response = await fetch('/api/rankings?view=cards', {
        cache: 'no-store', redirect: 'error', signal: AbortSignal.any([job.signal, AbortSignal.timeout(6000)]),
      });
      if (response.ok) ({ standings, pending } = await matchLibrary(await response.json(), tables));
    } catch {
      // Never delay the library or retain another session's results on failure.
    }
    if (job.signal.aborted) return;
    const snapshot = JSON.stringify(standings);
    if (this.previous !== snapshot) {
      this.previous = snapshot;
      await this.send('standings', standings);
    }
    if (!job.signal.aborted) this.timer = window.setTimeout(() => void this.refresh(), pending ? 5000 : 60000);
  }
}
