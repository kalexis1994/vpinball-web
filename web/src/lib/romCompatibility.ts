import type { RomInfo } from './types';

/** Match the Rust controller's arcade preference without changing the
 * script metadata stored in IndexedDB. ROM saves follow the selected set. */
export function playableRom(rom: RomInfo, available: ReadonlySet<string>): RomInfo {
  if (rom.embedded || rom.name?.toLowerCase() !== 'tom_14hb' || !available.has('tom_13')) return rom;
  return {
    ...rom,
    name: 'tom_13',
    zip: 'tom_13.zip',
    alternates: ['tom_14hb', ...rom.alternates.filter((name) => name.toLowerCase() !== 'tom_13')],
  };
}
