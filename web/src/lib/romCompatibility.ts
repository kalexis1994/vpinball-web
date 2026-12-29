import type { RomInfo } from './types';

const compatibleSets = new Map([
  ['tom_14hb', { set: 'tom_13', preferParent: true }],
  ['primus_103', { set: 'primus_104', preferParent: false }],
  ['pabst_101', { set: 'pabst_102', preferParent: false }],
]);

export function hasCompatibleSet(rom: RomInfo): boolean {
  return !rom.embedded && !!rom.name && compatibleSets.has(rom.name.toLowerCase());
}

/** Match the Rust controller's firmware selection without changing the
 * script metadata stored in IndexedDB. ROM saves follow the selected set. */
export function playableRom(rom: RomInfo, available: ReadonlySet<string>): RomInfo {
  if (rom.embedded || !rom.name) return rom;
  const requested = rom.name.toLowerCase();
  const match = compatibleSets.get(requested);
  if (!match || (!match.preferParent && available.has(requested)) || !available.has(match.set)) return rom;
  const selected = match.set;
  return {
    ...rom,
    name: selected,
    zip: selected + '.zip',
    alternates: [requested, ...rom.alternates.filter((name) => name.toLowerCase() !== selected)],
  };
}
