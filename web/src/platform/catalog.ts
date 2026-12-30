// Browser storage adapter. Files and archive bodies never enter a UI snapshot.
import { canReadZips } from '../lib/archive';
import { applyPlan, planImport, type Plan } from '../lib/ingest';
import * as storage from '../lib/library';
import { forgetLoadedTable } from '../lib/player';
import type { TableEntry } from '../lib/types';
import type { Dispatch } from './surface';
import { BundleExport } from './bundleExport';

export class Catalog {
  tables: TableEntry[] = [];
  private pending: Plan | null = null;
  private busy = false;

  private exports: BundleExport;

  constructor(private dispatch: Dispatch) {
    this.exports = new BundleExport(dispatch);
  }

  async refresh() {
    if (!storage.storageAvailable()) return this.dispatch('catalog', { unavailable: true });
    const [tables, roms, usage, packs] = await Promise.all([
      storage.loadLibrary(), storage.listRoms(), storage.storageUsage(), storage.listPacks(),
    ]);
    this.tables = tables;
    return this.dispatch('catalog', {
      tables, roms, packs, wpc: __VPW_WPC_SETS__, looseOnly: !canReadZips(), ...usage,
    });
  }

  async inspect(files: File[]) {
    if (!files.length || this.busy || this.pending) return;
    this.busy = true;
    try {
      const plan = await planImport(files, p => void this.dispatch('progress', p));
      this.pending = plan;
      await this.dispatch('review', {
        backglasses: plan.backglasses.map(({ file, tableName }) => ({ name: file.name, size: file.size, origin: tableName })),
        packs: plan.packs.map(({ key, file, layouts }) => ({
          name: key, size: file.size, origin: file.name, layouts: layouts.map(l => l.name),
        })),
        tables: plan.tables.map(t => ({
          name: t.parsed?.meta.tableName || t.fileName, size: t.size, origin: t.origin,
          replaces: Boolean(t.replaces), error: t.error, rom: t.matchedRom ?? t.parsed?.meta.rom,
          waiting: plan.waiting.includes(t),
        })),
        roms: plan.roms.map(r => ({
          name: r.set, size: r.size, origin: r.origin, replaces: r.replaces,
          unclaimed: plan.unclaimed.includes(r),
        })),
        adopted: plan.adopted.map(a => [a.table.tableName ?? a.table.fileName, a.set]),
        alternates: plan.alternates.map(a => [a.rom.set, a.tableName, a.asks]),
        errors: plan.errors,
      });
    } catch (e) {
      this.pending = null;
      await this.dispatch('error', String(e));
    } finally { this.busy = false; }
  }

  async execute(action: string, value: unknown) {
    if (action === 'prepare-bundle') return this.exports.prepare(String(value));
    if (action === 'save-bundle') return this.exports.save(value);
    if (action === 'preview-art') return this.exports.preview(value);
    if (action === 'close-art') return this.exports.closePreview();
    if (action === 'close-bundle') return this.exports.close();
    if (action === 'cancel') { this.pending = null; return; }
    if (action === 'apply' && this.pending) {
      const plan = this.pending;
      this.pending = null;
      const selections = Array.isArray(value) ? value : [];
      plan.packs.forEach((pack, index) => {
        const selected = Number(selections[index]);
        if (pack.layouts[selected]) pack.selected = selected;
      });
      const failures = await applyPlan(plan, {
        table: (file, parsed, ...companions) => storage.addTable(file, parsed ?? undefined, ...companions),
        backglass: storage.storeBackglass,
        rom: storage.addRom,
        pack: storage.storePack,
      }, progress => void this.dispatch('progress', progress));
      forgetLoadedTable();
      await this.refresh();
      await this.dispatch('stored', failures);
    }
    if (action === 'drop-table' || action === 'drop-rom' || action === 'drop-pack') {
      const id = String(value);
      if (action === 'drop-table') await storage.removeTable(id);
      else if (action === 'drop-pack') await storage.storePack(id);
      else await storage.removeRom(id);
      forgetLoadedTable();
      await this.refresh();
    }
  }
}
