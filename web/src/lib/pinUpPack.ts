import type { ZipEntry } from './archive';

export type PackLayout = { name: string; directory: string };
export type PinUpPack = { key: string; root: string; layouts: PackLayout[]; selected: number };
export const configFiles = ['triggers.pup', 'playlists.pup', 'screens.pup'];

// Discover complete sets of CSV files, never execute a pack's setup scripts.
// The directory containing PuP-Pack_Options owns the shared media tree.
export function discoverPacks(entries: ZipEntry[]): PinUpPack[] {
  const paths = new Set(entries.map(e => e.path.toLowerCase()));
  const packs = new Map<string, PinUpPack>();
  for (const { path } of entries) {
    if (!/\/screens\.pup$/i.test(path) || path.split('/').some(p => p === '..' || p === '.')) continue;
    const directory = path.slice(0, path.lastIndexOf('/'));
    const lower = directory.toLowerCase();
    if (!configFiles.every(file => paths.has(lower + '/' + file))) continue;
    const option = /\/(?:pup[-_ ]?pack[-_ ]?)?options?\//i.exec(directory);
    const root = option ? lower.slice(0, option.index) : lower;
    const key = root.split('/').pop();
    if (!key) continue;
    const pack = packs.get(root) ?? { key, root, selected: 0, layouts: [] as PackLayout[] };
    if (!pack.layouts.some(l => l.directory === lower)) {
      pack.layouts.push({ directory: lower, name: option ? directory.slice(option.index + option[0].length) : 'Default' });
    }
    packs.set(root, pack);
  }
  for (const pack of packs.values()) {
    pack.layouts.sort((a, b) => Number(b.directory === pack.root) - Number(a.directory === pack.root)
      || a.name.localeCompare(b.name, 'en', { numeric: true }));
  }
  return [...packs.values()];
}

export function packFiles(entries: ZipEntry[], root: string, layout: string) {
  const files = new Map<string, ZipEntry>();
  for (const entry of entries) {
    const path = entry.path.toLowerCase();
    if (!path.startsWith(root + '/') || path.split('/').includes('..')) continue;
    const relative = path.slice(root.length + 1);
    if (!configFiles.includes(relative)) files.set(relative, entry);
    if (path.startsWith(layout + '/')) {
      const name = path.slice(layout.length + 1);
      if (configFiles.includes(name)) files.set(name, entry);
    }
  }
  return files;
}
