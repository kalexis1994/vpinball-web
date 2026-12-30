// Working out what a pile of dropped files actually contains.
//
// The naive version of this asks the user to sort their own downloads: tables
// here, ROMs there, and unpack the archive first. That is the computer refusing
// to do arithmetic it is perfectly capable of. What arrives from a table site is
// one zip with a table, its ROM, and a readme in it, or a table one week and its
// ROM the next.
//
// So the order of operations is: find every table, ask each one which machine it
// is — which means reading its script, because the VPX format has no field for
// it — and only then go looking for that firmware. Looking for ROMs first would
// mean not knowing which of them matter.
//
// The second half is the one that makes this worth writing. The ROMs found are
// matched against the tables **already in the library**, not only the ones
// arriving. A table stored months ago without its firmware is not a mistake to
// be corrected; it is a table waiting, and the moment its ROM turns up in
// somebody's zip it should start working. Nothing about that requires the user
// to remember which table it was for.

import { listZip, NotAZip, readZipEntry, isTableFile, isZip, type ZipEntry } from './archive';
import { loadLibrary, listRoms, parseTableFile, sameEdition } from './library';
import { playableRom } from './romCompatibility';
import { collectFlexMedia, isFlexMedia } from './flexMedia';
import { discoverPacks, type PinUpPack } from './pinUpPack';
import type { ParsedTable, RomInfo, RomStatus, TableEntry } from './types';
import type { StoredPack } from './library';
import { collectMusic, collectOriginals } from './tableCompanions';
import { packArchive } from './bundle/packArchive';

/** A table found somewhere in what was dropped. */
export interface FoundTable {
  originals?: Map<string, Blob>;
  music?: () => Promise<Map<string, Blob>>;
  flexMedia?: Blob;
  /** Stable key across preview and import. */
  id: string;
  /** Where it came from, written for a person: `pack.zip → tables/f14.vpx`. */
  origin: string;
  fileName: string;
  size: number;
  file: File;
  /** What the parse found, or null if it could not be read. */
  parsed: ParsedTable | null;
  error: string | null;
  /** The PinMAME set it needs, lowercased, or null if it needs none. */
  romSet: string | null;
  /** Firmware selected from the combined library, separate from VPX metadata. */
  matchedRom?: RomInfo;
  romStatus: RomStatus;
  /** Other sets its script mentions. */
  alternates: string[];
  /** Whether the library already holds this exact file, so this replaces it. */
  replaces: TableEntry | null;
}

/** A ROM set found somewhere in what was dropped. */
export interface FoundRom {
  id: string;
  /** Set name, lowercased: `f14_l1`. */
  set: string;
  origin: string;
  size: number;
  file: File;
  /** Whether the library already has a ROM under this name. */
  replaces: boolean;
}

/** A table already in the library that one of the incoming ROMs completes. */
export interface Adoption {
  table: TableEntry;
  set: string;
}

/** An incoming ROM that some table mentions, but not as the one it asks for. */
export interface AlternateMatch {
  rom: FoundRom;
  /** The table that mentions it. */
  tableName: string;
  /** What that table actually asks for. */
  asks: string;
}

export interface Plan {
  backglasses: { file: File; tableName: string; tableId: string }[];
  packs: (PinUpPack & { file: File })[];
  tables: FoundTable[];
  roms: FoundRom[];
  /** Library tables that stop being orphans if this is accepted. */
  adopted: Adoption[];
  /** Incoming tables that will still be waiting for firmware afterwards. */
  waiting: FoundTable[];
  /** ROMs nothing here and nothing stored asks for. */
  unclaimed: FoundRom[];
  /** ROMs that match an alternate rather than what the table asks for. */
  alternates: AlternateMatch[];
  /** Files that could not be read, and why. */
  errors: string[];
  /** True when there is nothing at all to do. */
  empty: boolean;
}

/** What the caller is told while a big archive is being read. */
export interface Progress {
  stage: 'opening' | 'reading' | 'matching';
  /** The file being worked on. */
  name: string;
  done: number;
  total: number;
}

/** A candidate pulled out of the input, before anything is known about it. */
interface Candidate {
  originals?: Map<string, Blob>;
  music?: () => Promise<Map<string, Blob>>;
  origin: string;
  name: string;
  openFile: () => Promise<File>;
  flexMedia?: () => Promise<Blob | undefined>;
}

/**
 * Looks at what was dropped and says what would happen, without doing any of it.
 *
 * Nothing is written here. The result is what the review modal shows, and
 * `applyPlan` is what carries it out.
 */
export async function planImport(
  files: File[],
  onProgress?: (p: Progress) => void,
): Promise<Plan> {
  const errors: string[] = [];
  const tableFiles: Candidate[] = [];
  const glassFiles: Candidate[] = [];
  const isGlass = (name: string) => /\.directb2s$/i.test(name);
  const romFiles: Candidate[] = [];
  const packs: Plan['packs'] = [];

  // --- Unpack ---------------------------------------------------------------

  for (const file of files) {
    onProgress?.({ stage: 'opening', name: file.name, done: 0, total: files.length });

    if (isGlass(file.name)) {
      glassFiles.push(fromFile(file));
      continue;
    }
    if (isTableFile(file.name)) {
      tableFiles.push(fromFile(file));
      continue;
    }
    if (!isZip(file.name)) {
      errors.push(file.name + ': expected a .vpx, .vpb, .directb2s or .zip file');
      continue;
    }

    let entries: ZipEntry[];
    try {
      entries = await listZip(file);
    } catch (e) {
      errors.push(`${file.name}: ${message(e)}`);
      continue;
    }

    // Is this a ROM set, or a bag with tables and ROM sets in it?
    //
    // A PinMAME ROM zip holds the machine's raw memory images — `u26`, `.rom`,
    // `.bin` — and never a table or another zip. So anything holding either of
    // those is an archive to be opened, and anything else is firmware named
    // after the file it arrived in.
    const foundPacks = discoverPacks(entries);
    for (const pack of foundPacks) packs.push({ ...pack, file });
    const inner = entries.filter((e) => !isFlexMedia(e.path) && (isTableFile(e.name) || isZip(e.name) || isGlass(e.name)));
    if (inner.length === 0) {
      if (foundPacks.length) continue;
      romFiles.push(fromFile(file));
      continue;
    }

    const single = inner.filter(e => isTableFile(e.name)).length === 1;
    for (const entry of inner) {
      const origin = `${file.name} → ${entry.path}`;
      const originals = new Map<string, Blob>();
      const candidate: Candidate = {
        originals,
        origin,
        name: entry.name,
        music: () => collectMusic(file, entry, entries),
        flexMedia: async () => {
          await collectOriginals(file, entry, entries, originals, single);
          return collectFlexMedia(file, entry, entries, (clip, done, total) =>
            onProgress?.({ stage: 'reading', name: 'Converting ' + clip, done, total }), originals);
        },
        openFile: async () => new File([await readZipEntry(file, entry) as BlobPart], entry.name),
      };
      if (isGlass(entry.name)) glassFiles.push(candidate);
      else (isTableFile(entry.name) ? tableFiles : romFiles).push(candidate);
    }
  }

  // --- Read the tables ------------------------------------------------------
  //
  // Before the ROMs, and this is the whole reason the flow is shaped this way:
  // until a table has been read there is no telling which firmware matters.

  const stored = await loadLibrary().catch(() => [] as TableEntry[]);
  const tables: FoundTable[] = [];

  for (const [i, candidate] of tableFiles.entries()) {
    onProgress?.({
      stage: 'reading',
      name: candidate.name,
      done: i,
      total: tableFiles.length,
    });

    let file: File;
    let flexMedia: Blob | undefined;
    try {
      file = await candidate.openFile();
      flexMedia = await candidate.flexMedia?.();
    } catch (e) {
      errors.push(`${candidate.origin}: ${message(e)}`);
      continue;
    }

    let parsed: ParsedTable | null = null;
    let error: string | null = null;
    try {
      parsed = await parseTableFile(file);
    } catch (e) {
      error = message(e);
      errors.push(`${candidate.origin}: ${error}`);
    }

    const rom = parsed?.meta.rom;
    tables.push({
      id: `t${i}`,
      origin: candidate.origin,
      fileName: candidate.name,
      music: candidate.music,
      originals: candidate.originals,
      flexMedia,
      size: file.size,
      file,
      parsed,
      error,
      romSet: rom?.name ? rom.name.toLowerCase() : null,
      romStatus: rom?.status ?? 'unknown',
      alternates: (rom?.alternates ?? []).map((a) => a.toLowerCase()),
      replaces:
        stored.find((e) => sameEdition(e, file, parsed)) ?? null,
    });
  }

  // Resolve by exact stem only. Different editions can use the same firmware.
  const backglasses: Plan['backglasses'] = [];
  const stem = (name: string) => name.replace(/\.[^.]+$/, '').toLowerCase();
  for (const candidate of glassFiles) {
    const matches = (entry: { fileName: string }) => stem(entry.fileName) === stem(candidate.name);
    const incoming = tables.filter(matches);
    const targets = incoming.length ? incoming : stored.filter(matches);
    if (targets.length !== 1 || backglasses.some(g => g.tableId === targets[0].id)) {
      errors.push(candidate.origin + ': expected one table with the same file name');
      continue;
    }
    try {
      const file = await candidate.openFile();
      if (file.size > 64 * 1024 * 1024) throw new Error('DirectB2S exceeds 64 MiB');
      backglasses.push({ file, tableName: targets[0].fileName, tableId: targets[0].id });
    } catch (e) { errors.push(candidate.origin + ': ' + message(e)); }
  }

  // --- And now the ROMs -----------------------------------------------------

  onProgress?.({ stage: 'matching', name: '', done: 0, total: 0 });

  const held = new Set(await listRoms());
  const roms: FoundRom[] = [];
  const seen = new Set<string>();

  for (const [i, candidate] of romFiles.entries()) {
    const set = candidate.name.replace(/\.zip$/i, '').toLowerCase();
    // The same set twice in one drop — a zip and a loose copy, say. The first
    // wins; taking both would just write one over the other.
    if (seen.has(set)) continue;
    seen.add(set);

    let file: File;
    try {
      file = await candidate.openFile();
    } catch (e) {
      errors.push(`${candidate.origin}: ${message(e)}`);
      continue;
    }

    roms.push({
      id: `r${i}`,
      set,
      origin: candidate.origin,
      size: file.size,
      file,
      replaces: held.has(set),
    });
  }

  // --- Match ----------------------------------------------------------------

  const arriving = new Set(roms.map((r) => r.set));
  const willHave = new Set([...held, ...arriving]);
  for (const table of tables) {
    if (!table.parsed) continue;
    table.matchedRom = playableRom(table.parsed.meta.rom, willHave);
    table.romSet = table.matchedRom.name?.toLowerCase() ?? null;
  }
  for (const table of stored) table.rom = playableRom(table.rom, willHave);

  // Tables already stored, waiting for firmware, that one of these completes.
  const adopted: Adoption[] = [];
  for (const table of stored) {
    const set = table.rom.name?.toLowerCase() ?? null;
    if (table.rom.embedded || table.rom.status !== 'required' || set === null) continue;
    if (held.has(set) || !arriving.has(set)) continue;
    // A table being replaced in this same import is not an adoption: it is
    // reported once, as the table it is.
    if (tables.some((t) => t.replaces?.id === table.id)) continue;
    adopted.push({ table, set });
  }

  const waiting = tables.filter(
    (t) => !t.matchedRom?.embedded && t.romStatus === 'required' && t.romSet !== null && !willHave.has(t.romSet),
  );

  // Which sets anything at all is asking for, incoming or stored.
  const wanted = new Set<string>();
  for (const t of tables) if (t.romSet) wanted.add(t.romSet);
  for (const t of stored) if (t.rom.name) wanted.add(t.rom.name.toLowerCase());

  const unclaimed = roms.filter((r) => !wanted.has(r.set));

  // A ROM nothing asks for by name, but that some table names as another
  // version of itself. Worth saying: it is almost certainly the right machine
  // and the wrong revision, and the table will not start on it.
  const alternates: AlternateMatch[] = [];
  for (const rom of unclaimed) {
    const incoming = tables.find((t) => t.alternates.includes(rom.set) && t.romSet);
    if (incoming) {
      alternates.push({
        rom,
        tableName: incoming.parsed?.meta.tableName ?? incoming.fileName,
        asks: incoming.romSet!,
      });
      continue;
    }
    const existing = stored.find(
      (t) => t.rom.alternates.some((a) => a.toLowerCase() === rom.set) && t.rom.name,
    );
    if (existing) {
      alternates.push({
        rom,
        tableName: existing.tableName ?? existing.fileName,
        asks: existing.rom.name!.toLowerCase(),
      });
    }
  }

  return {
    tables,
    roms,
    adopted,
    waiting,
    unclaimed,
    alternates,
    errors,
    packs,
    backglasses,
    empty: !tables.length && !roms.length && !packs.length && !backglasses.length,
  };
}

export function packKey(entries: ZipEntry[]) {
  return discoverPacks(entries)[0]?.key;
}

/** Carries out a plan the user has accepted. */
export async function applyPlan(
  plan: Plan,
  add: {
    table: (file: File, parsed: ParsedTable | null, glass?: File, flexMedia?: Blob, music?: Map<string, Blob>,
      originals?: Map<string, Blob>, pack?: StoredPack) => Promise<unknown>;
    backglass?: (id: string, file: File) => Promise<void>;
    rom: (file: File) => Promise<unknown>;
    pack?: (key: string, file: File, root: string, layout: string) => Promise<unknown>;
  },
  onProgress?: (p: Progress) => void,
): Promise<string[]> {
  const failures: string[] = [];
  const existing = plan.backglasses.filter(g => !plan.tables.some(t => t.id === g.tableId));
  const total = plan.tables.length + plan.roms.length + plan.packs.length + existing.length;
  let done = 0;
  for (const { file, tableId } of existing) {
    onProgress?.({ stage: 'reading', name: file.name, done: done++, total });
    try {
      if (!add.backglass) throw new Error('Backglass storage unavailable');
      await add.backglass(tableId, file);
    } catch (e) { failures.push(file.name + ': ' + message(e)); }
  }
  for (const { key, file, root, layouts, selected } of plan.packs) {
    onProgress?.({ stage: 'reading', name: file.name, done: done++, total });
    try {
      // A matching table owns the pack. Avoid a second multi-GB global copy.
      if (plan.tables.some(t => t.parsed && !t.parsed.meta.bundleId && (t.parsed.meta.mediaKey ?? t.romSet) === key)) continue;
      if (!add.pack) throw new Error('PinUp storage unavailable');
      await add.pack(key, file, root, layouts[selected].directory);
    } catch (e) { failures.push(file.name + ': ' + message(e)); }
  }

  // Store firmware first so tables are playable even during a long import.
  for (const rom of plan.roms) {
    onProgress?.({ stage: 'reading', name: rom.file.name, done: done++, total });
    try {
      await add.rom(rom.file);
    } catch (e) {
      failures.push(`${rom.origin}: ${message(e)}`);
    }
  }

  for (const table of plan.tables) {
    onProgress?.({ stage: 'reading', name: table.fileName, done: done++, total });
    if (!table.parsed) {
      // It could not be read when the plan was built, and nothing has changed.
      failures.push(`${table.origin}: ${table.error ?? 'could not be read'}`);
      continue;
    }
    try {
      const key = table.parsed.meta.mediaKey ?? table.romSet;
      const matches = plan.packs.filter(p => p.key === key);
      if (matches.length > 1) throw new Error('Multiple PuP packs match this table');
      const match = matches[0];
      const pack = match && !table.parsed.meta.bundleId
        ? { archive: match.file as Blob, root: match.root, layout: match.layouts[match.selected].directory }
        : undefined;
      if (pack) pack.archive = await packArchive(pack);
      await add.table(table.file, table.parsed, plan.backglasses.find(g => g.tableId === table.id)?.file,
        table.flexMedia, await table.music?.(), table.originals, pack);
    } catch (e) {
      failures.push(`${table.origin}: ${message(e)}`);
    }
  }

  return failures;
}

function fromFile(file: File): Candidate {
  // Preserve the file backing for IndexedDB, especially for multi-GB firmware.
  return {
    origin: file.name,
    name: file.name,
    openFile: async () => file,
  };
}

function message(e: unknown): string {
  if (e instanceof NotAZip) return e.message;
  return e instanceof Error ? e.message : String(e);
}
