// Table library persisted in IndexedDB.
//
// We store the `.vpx` as a Blob directly: IndexedDB keeps them out of line, so
// a 100+ MB table never passes through the JS heap when reading or writing it.
// The metadata goes in its own store so the menu can be listed without
// touching the files.

import type { ParsedTable, TableEntry } from './types';
import { hasCompatibleSet, playableRom } from './romCompatibility';
import ParseWorker from './parse.worker?worker';
import type { ParseRequest, ParseResponse } from './parse.worker';

const DB_NAME = 'vpinball-web';
const DB_VERSION = 5;
const STORE_PACKS = 'pinup';

const STORE_TABLES = 'tables'; // TableEntry, keyPath: id
const STORE_FILES = 'files'; // Blob of the .vpx, key: id
const STORE_THUMBS = 'thumbs'; // Blob of the screenshot, key: id
const STORE_ROMS = 'roms'; // Blob of the ROM zip, key: set name, lowercased
const STORE_SAVES = 'saves'; // The machine's CMOS, key: set name, lowercased
const STORE_VALUES = 'values'; // What a table saved with SaveValue, key: table id
const STORE_BAKES = 'bakes'; // A GiBake, key: the table's load key

export class StorageUnavailable extends Error {
  constructor() {
    super('This browser does not expose IndexedDB.');
    this.name = 'StorageUnavailable';
  }
}

export function storageAvailable(): boolean {
  return typeof indexedDB !== 'undefined';
}

// --- Minimal wrapper over IndexedDB ------------------------------------------

let dbPromise: Promise<IDBDatabase> | null = null;

function openDb(): Promise<IDBDatabase> {
  if (!storageAvailable()) return Promise.reject(new StorageUnavailable());

  dbPromise ??= new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains(STORE_TABLES)) {
        db.createObjectStore(STORE_TABLES, { keyPath: 'id' });
      }
      for (const name of [
        STORE_FILES,
        STORE_PACKS,
        STORE_THUMBS,
        STORE_ROMS,
        STORE_SAVES,
        STORE_BAKES,
        STORE_VALUES,
      ]) {
        if (!db.objectStoreNames.contains(name)) db.createObjectStore(name);
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('could not open the DB'));
  });

  return dbPromise;
}

/** Wraps an `IDBRequest` in a promise. */
function promisify<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('the operation failed'));
  });
}

/**
 * Runs `run` inside a transaction and, if it writes, only resolves once the
 * transaction commits. Without waiting for the commit a write can report OK
 * and abort afterwards.
 */
async function transact<T>(
  stores: string[],
  mode: IDBTransactionMode,
  run: (tx: IDBTransaction) => Promise<T>,
): Promise<T> {
  const db = await openDb();
  const tx = db.transaction(stores, mode);

  const done = new Promise<void>((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onabort = () => reject(tx.error ?? new Error('transaction aborted'));
    tx.onerror = () => reject(tx.error ?? new Error('error in the transaction'));
  });

  const result = await run(tx);
  if (mode !== 'readonly') await done;
  return result;
}

// --- Metadata ----------------------------------------------------------------

export async function loadLibrary(): Promise<TableEntry[]> {
  try {
    const entries = await transact([STORE_TABLES], 'readonly', (tx) =>
      promisify(tx.objectStore(STORE_TABLES).getAll() as IDBRequest<TableEntry[]>),
    );
    if (entries.some((entry) => hasCompatibleSet(entry.rom))) {
      const available = new Set(await listRoms());
      for (const entry of entries) entry.rom = playableRom(entry.rom, available);
    }
    return entries.sort((a, b) => a.addedAt - b.addedAt);
  } catch {
    // First visit, or the browser denied us storage.
    return [];
  }
}

// --- Adding tables -----------------------------------------------------------

let worker: Worker | null = null;
let nextRequestId = 0;

/**
 * Reads a `.vpx` without storing anything.
 *
 * Separate from `addTable` because the import flow has to know what a file *is*
 * before it can ask whether to keep it: which table, and which ROM it wants.
 * The answer to both is in the script, and finding it means parsing.
 */
export function parseTable(bytes: ArrayBuffer): Promise<ParsedTable> {
  return parseInWorker(bytes);
}

export async function parseTableFile(file: File): Promise<ParsedTable> {
  if (!/\.vpb$/i.test(file.name)) return parseTable(await file.arrayBuffer());
  const { inspectImport } = await import('./bundle/import');
  const { identity, view, set } = await inspectImport(file);
  const parsed = await parseInWorker(await view.arrayBuffer(), set);
  parsed.meta.bundleId = identity;
  return parsed;
}

export function sameEdition(entry: TableEntry, file: File, parsed: ParsedTable | null) {
  if (entry.reviewedEdition !== undefined && parsed?.meta.reviewedEdition !== undefined
      && entry.reviewedEdition !== parsed.meta.reviewedEdition) return false;
  return entry.fileName === file.name && entry.fileSize === file.size
    && entry.bundleId === parsed?.meta.bundleId;
}

function parseInWorker(bytes: ArrayBuffer, scopedSet?: string): Promise<ParsedTable> {
  const current = (worker ??= new ParseWorker());
  const id = String(nextRequestId++);

  return new Promise((resolve, reject) => {
    const cleanup = () => {
      current.removeEventListener('message', onMessage);
      current.removeEventListener('error', onError);
      current.removeEventListener('messageerror', onError);
    };
    const onError = (event: Event) => {
      cleanup();
      if (worker === current) {
        worker = null;
        current.terminate();
      }
      reject(new Error(event instanceof ErrorEvent && event.message || 'Table reader failed to respond.'));
    };
    const onMessage = (event: MessageEvent<ParseResponse>) => {
      if (event.data.id !== id) return;
      cleanup();
      if (event.data.ok) resolve(event.data.result);
      else reject(new Error(event.data.error));
    };
    current.addEventListener('message', onMessage);
    current.addEventListener('error', onError);
    current.addEventListener('messageerror', onError);
    // We transfer the buffer: no copy, but `bytes` becomes unusable here.
    try {
      current.postMessage({ id, bytes, scopedSet } satisfies ParseRequest, [bytes]);
    } catch (error) {
      cleanup();
      reject(error);
    }
  });
}

/**
 * Match loose tables by name and size. A bundle must also have the same
 * verified index digest before it can replace an existing edition.
 */
export async function addTable(file: File, known?: ParsedTable, glass?: File, flexMedia?: Blob,
  music?: Map<string, Blob>, originals?: Map<string, Blob>, pack?: StoredPack): Promise<TableEntry> {
  // The `File` is stored as is; the ArrayBuffer is only for the parsing and is
  // transferred to the worker, so the 100+ MB are not duplicated on the heap.
  //
  // `known` is what the import flow already found out when it built its preview.
  // Parsing a hundred-megabyte table twice to show it and then keep it is the
  // sort of thing that makes an import feel broken.

/** A fresh id for a library entry.
 *
 * `crypto.randomUUID` exists only in secure contexts, and this player
 * deliberately runs on plain-http LAN addresses too — the same pages that
 * already cost us the audio worklet and WebGPU. `getRandomValues` has no such
 * restriction, and building the UUID by hand from it is the whole fallback.
 */
function newId(): string {
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
  bytes[8] = (bytes[8] & 0x3f) | 0x80; // variant 10
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}
  const parsed = known ?? (await parseTableFile(file));

  const existing = (await loadLibrary()).find(
    (e) => sameEdition(e, file, parsed),
  );
  const id = existing?.id ?? newId();

  const entry: TableEntry = {
    id,
    fileName: file.name,
    fileSize: file.size,
    addedAt: existing?.addedAt ?? Date.now(),
    ...parsed.meta,
  };

  const thumb =
    parsed.screenshot && parsed.meta.thumbMime
      ? new Blob([parsed.screenshot as BlobPart], { type: parsed.meta.thumbMime })
      : null;

  await transact([STORE_TABLES, STORE_FILES, STORE_THUMBS], 'readwrite', async (tx) => {
    tx.objectStore(STORE_TABLES).put(entry);
    tx.objectStore(STORE_FILES).put(file, id);
    if (glass) tx.objectStore(STORE_FILES).put(glass, 'directb2s:' + id);
    if (flexMedia) tx.objectStore(STORE_FILES).put(flexMedia, 'flexdmd:' + id);
    if (music?.size) tx.objectStore(STORE_FILES).put(music, 'music:' + id);
    if (originals) tx.objectStore(STORE_FILES).put(originals, 'originals:' + id);
    if (pack && !entry.bundleId) tx.objectStore(STORE_FILES).put(pack, 'pinup:' + id);
    removeLegacyPreviews(tx, id);
    if (parsed.preview) {
      const photo = new Blob([parsed.preview as BlobPart], { type: 'image/jpeg' });
      tx.objectStore(STORE_THUMBS).put(photo, previewKey(id));
    } else tx.objectStore(STORE_THUMBS).delete(previewKey(id));
    if (thumb) tx.objectStore(STORE_THUMBS).put(thumb, id);
    else tx.objectStore(STORE_THUMBS).delete(id);
  });

  return entry;
}

export async function removeTable(id: string): Promise<TableEntry[]> {
  await transact([STORE_TABLES, STORE_FILES, STORE_THUMBS], 'readwrite', async (tx) => {
    tx.objectStore(STORE_TABLES).delete(id);
    tx.objectStore(STORE_FILES).delete(id);
    tx.objectStore(STORE_FILES).delete('directb2s:' + id);
    tx.objectStore(STORE_FILES).delete('flexdmd:' + id);
    tx.objectStore(STORE_FILES).delete('music:' + id);
    tx.objectStore(STORE_FILES).delete('originals:' + id);
    tx.objectStore(STORE_FILES).delete('pinup:' + id);
    removeLegacyPreviews(tx, id);
    tx.objectStore(STORE_THUMBS).delete(id);
    tx.objectStore(STORE_THUMBS).delete(previewKey(id));
  });
  return loadLibrary();
}

/** Wipes the whole library. */
export async function clearLibrary(): Promise<void> {
  await transact([STORE_TABLES, STORE_FILES, STORE_THUMBS, STORE_PACKS], 'readwrite', async (tx) => {
    tx.objectStore(STORE_PACKS).clear();
    tx.objectStore(STORE_TABLES).clear();
    tx.objectStore(STORE_FILES).clear();
    tx.objectStore(STORE_THUMBS).clear();
  });
}

export function listPacks() {
  return transact([STORE_PACKS], 'readonly', tx =>
    promisify(tx.objectStore(STORE_PACKS).getAllKeys() as IDBRequest<string[]>));
}

export type StoredPack = { archive: Blob; root: string; layout: string };

export async function readPackSelection(key: string): Promise<StoredPack | undefined> {
  const stored = await transact([STORE_PACKS], 'readonly', tx =>
    promisify(tx.objectStore(STORE_PACKS).get(key) as IDBRequest<Blob | StoredPack | undefined>));
  return stored instanceof Blob ? { archive: stored, root: key, layout: key } : stored;
}

export async function readPack(key: string) {
  return (await readPackSelection(key))?.archive;
}

export function storePack(key: string, file?: File, root = key, layout = root) {
  return transact([STORE_PACKS], 'readwrite', async tx => {
    const store = tx.objectStore(STORE_PACKS);
    if (file) store.put({ archive: file, root, layout }, key);
    else store.delete(key);
  });
}

export async function storeBackglass(id: string, file: File): Promise<void> {
  await transact([STORE_TABLES, STORE_FILES], 'readwrite', async tx => {
    if (!await promisify(tx.objectStore(STORE_TABLES).count(id))) throw new Error('Missing table');
    tx.objectStore(STORE_FILES).put(file, 'directb2s:' + id);
  });
}

export function readBackglass(id: string) {
  return readCompanion('directb2s:' + id);
}

export function readMusic(id: string) {
  return transact([STORE_FILES], 'readonly', tx =>
    promisify(tx.objectStore(STORE_FILES).get('music:' + id) as IDBRequest<Map<string, Blob> | undefined>));
}

export async function tableMedia(table: TableEntry): Promise<import('./bundle/media').TableMedia> {
  if (table.bundleId) {
    const source = await readLibraryBlob(table.id);
    if (!source) throw new Error('Missing table bundle');
    const { inspectBundle } = await import('./bundle/transfer');
    const { openMedia } = await import('./bundle/media');
    return openMedia(source, (await inspectBundle(source)).index);
  }
  const { id } = table;
  const local = <T>(prefix: string) => transact([STORE_FILES], 'readonly', tx =>
    promisify(tx.objectStore(STORE_FILES).get(prefix + id) as IDBRequest<T | undefined>));
  const [display, music, originals, linked] = await Promise.all([
    readLibraryBlob('flexdmd:' + id), readMusic(id), local<Map<string, Blob>>('originals:'), local<StoredPack>('pinup:'),
  ]);
  const key = table.mediaKey ?? table.rom.name?.toLowerCase();
  const pack = linked ?? (key ? await readPackSelection(key) : undefined);
  return { display, music, originals, pack };
}

export function readFlexMedia(id: string) {
  return readCompanion('flexdmd:' + id);
}

export function readLibraryBlob(key: string): Promise<Blob | undefined> {
  return transact([STORE_FILES], 'readonly', tx =>
    promisify(tx.objectStore(STORE_FILES).get(key) as IDBRequest<Blob | undefined>));
}

async function readCompanion(key: string): Promise<Uint8Array | undefined> {
  const blob = await readLibraryBlob(key);
  return blob && new Uint8Array(await blob.arrayBuffer());
}

/** The player gets a VPX or a VPB with separately paged firmware. */
export async function readTableFile(id: string): Promise<Uint8Array> {
  const blob = await readLibraryBlob(id);
  if (!blob) throw new Error(`table ${id} is not in the library`);
  if (blob instanceof File && /\.vpb$/i.test(blob.name)) {
    const { playbackBlob } = await import('./bundle/import');
    return new Uint8Array(await (await playbackBlob(blob)).arrayBuffer());
  }
  return new Uint8Array(await blob.arrayBuffer());
}

export async function readBundleRom(id: string, set: string) {
  const blob = await readLibraryBlob(id);
  if (!blob) throw new Error('Missing bundle');
  const { scopedFirmware } = await import('./bundle/import');
  return scopedFirmware(blob, set);
}

// Derived previews are independent of the original screenshot and can be
// regenerated from an existing library without another import.
function removeLegacyPreviews(tx: IDBTransaction, id: string) {
  const thumbs = tx.objectStore(STORE_THUMBS);
  for (const prefix of ['launcher-v1:', 'launcher-v2:', 'launcher-v3:']) thumbs.delete(prefix + id);
}
const previewKey = (id: string) => 'launcher-v4:' + id;

export async function cachedPreview(id: string): Promise<ArrayBuffer | null> {
  const blob = await transact([STORE_THUMBS], 'readonly', tx =>
    promisify(tx.objectStore(STORE_THUMBS).get(previewKey(id)) as IDBRequest<Blob | undefined>));
  return blob ? blob.arrayBuffer() : null;
}

export async function cachePreview(id: string, bytes: ArrayBuffer): Promise<void> {
  const blob = new Blob([bytes], { type: 'image/jpeg' });
  await transact([STORE_TABLES, STORE_THUMBS], 'readwrite', async tx => {
    if (await promisify(tx.objectStore(STORE_TABLES).getKey(id))) {
      tx.objectStore(STORE_THUMBS).put(blob, previewKey(id));
      removeLegacyPreviews(tx, id);
    }
  });
}

/** Encoded thumbnail bytes, or null if the table ships no screenshot. */
export async function readThumbnail(entry: TableEntry): Promise<ArrayBuffer | null> {
  if (!entry.thumbMime) return null;
  try {
    const blob = await transact([STORE_THUMBS], 'readonly', (tx) =>
      promisify(tx.objectStore(STORE_THUMBS).get(entry.id) as IDBRequest<Blob | undefined>),
    );
    return blob ? await blob.arrayBuffer() : null;
  } catch {
    return null;
  }
}

// --- ROMs --------------------------------------------------------------------
//
// A ROM table's rules are not in the `.vpx`: they are in the machine's firmware,
// which is copyrighted and ships separately as a zip named after the set. So
// the player needs both, and they are kept apart because one ROM serves every
// table built on that machine.

/** The set name a zip is for, taken from its file name: `F14_L1.zip` -> `f14_l1`. */
export function romSetName(file: File): string {
  return file.name.replace(/\.zip$/i, '').toLowerCase();
}

/** Adds a ROM zip to the library, replacing any earlier one for the same set. */
export async function addRom(file: File): Promise<string> {
  const set = romSetName(file);
  await transact([STORE_ROMS], 'readwrite', async (tx) => {
    tx.objectStore(STORE_ROMS).put(file, set);
  });
  return set;
}

/** The set names the library has ROMs for. */
export async function listRoms(): Promise<string[]> {
  try {
    const keys = await transact([STORE_ROMS], 'readonly', (tx) =>
      promisify(tx.objectStore(STORE_ROMS).getAllKeys() as IDBRequest<IDBValidKey[]>),
    );
    return keys.map(String).sort();
  } catch {
    return [];
  }
}

export async function removeRom(set: string): Promise<void> {
  await transact([STORE_ROMS, STORE_SAVES], 'readwrite', async (tx) => {
    tx.objectStore(STORE_ROMS).delete(set);
    tx.objectStore(STORE_SAVES).delete(set);
  });
}

/** Leave large ZIPs backed by IndexedDB until a worker needs a range. */
export async function readRom(set: string): Promise<Blob | null> {
  try {
    const blob = await transact([STORE_ROMS], 'readonly', (tx) =>
      promisify(tx.objectStore(STORE_ROMS).get(set.toLowerCase()) as IDBRequest<Blob | undefined>),
    );
    return blob ?? null;
  } catch {
    return null;
  }
}

/**
 * The machine's battery-backed memory: its settings, audits and high scores.
 *
 * Saving it is what makes a machine feel like the same machine next time. A
 * fresh one is not broken, it is just factory-new — and it costs a few seconds
 * at start-up while the ROM writes its defaults.
 */
export async function readMachineState(set: string): Promise<Uint8Array | null> {
  try {
    const blob = await transact([STORE_SAVES], 'readonly', (tx) =>
      promisify(tx.objectStore(STORE_SAVES).get(set.toLowerCase()) as IDBRequest<Blob | undefined>),
    );
    return blob ? new Uint8Array(await blob.arrayBuffer()) : null;
  } catch {
    return null;
  }
}

/**
 * What the table itself saved, as opposed to what its machine did.
 *
 * `SaveValue` is Visual Pinball's own key-value store and a table keeps its
 * options and often its high scores there — a different place from the ROM's
 * battery-backed memory, and a table with no ROM at all has only this one. A
 * flat list of key and value, which is the shape the player hands over.
 */
export async function readTableValues(key: string): Promise<string[]> {
  try {
    const rows = await transact([STORE_VALUES], 'readonly', (tx) =>
      promisify(tx.objectStore(STORE_VALUES).get(key) as IDBRequest<string[] | undefined>),
    );
    return rows ?? [];
  } catch {
    return [];
  }
}

export async function writeTableValues(key: string, pairs: string[]): Promise<void> {
  await transact([STORE_VALUES], 'readwrite', async (tx) => {
    tx.objectStore(STORE_VALUES).put(pairs, key);
  });
}

export async function writeMachineState(set: string, data: Uint8Array): Promise<void> {
  await transact([STORE_SAVES], 'readwrite', async (tx) => {
    tx.objectStore(STORE_SAVES).put(new Blob([data as BlobPart]), set.toLowerCase());
  });
}

/** How much space the library takes up, according to the browser. */
export async function storageUsage(): Promise<{ usage: number; quota: number } | null> {
  if (!navigator.storage?.estimate) return null;
  const { usage = 0, quota = 0 } = await navigator.storage.estimate();
  return { usage, quota };
}

// -- the baked lightmaps ------------------------------------------------------

/**
 * A traced GI bake, exactly as the wasm baker hands it over and the player
 * takes it back. Tens of millions of rays went into `data`, which is the
 * whole reason it is kept: the second visit to a table pays nothing.
 */
export interface GiBake {
  /** Bump when the baker's output changes shape or meaning. */
  version: number;
  width: number;
  height: number;
  layers: number;
  /** The layers' half floats, one after another. */
  data: ArrayBuffer;
  /** Each layer's lamp names, for finding the lamps again. */
  groups: string[][];
}

/** The baker's current output shape. */
export const BAKE_VERSION = 3;

export async function readBake(key: string): Promise<GiBake | null> {
  const bake = await transact([STORE_BAKES], 'readonly', (tx) =>
    promisify(tx.objectStore(STORE_BAKES).get(key) as IDBRequest<GiBake | undefined>),
  );
  // A bake from an older baker is not half-usable: the shapes moved.
  return bake && bake.version === BAKE_VERSION ? bake : null;
}

export async function writeBake(key: string, bake: GiBake): Promise<void> {
  await transact([STORE_BAKES], 'readwrite', (tx) =>
    promisify(tx.objectStore(STORE_BAKES).put(bake, key)),
  );
}
