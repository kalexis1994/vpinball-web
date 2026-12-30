import { listZip, type ZipEntry } from '../archive';
import { discoverPacks } from '../pinUpPack';
import type { StoredPack } from '../library';

export function safeRelative(path: string) {
  return typeof path === 'string' && path.length > 0 && path.length <= 1024
    && !/[\\:\x00-\x1f]/.test(path) && path.split('/').every(p => p && p !== '.' && p !== '..');
}

export async function checkPack(pack: StoredPack) {
  if (!safeRelative(pack.root) || !safeRelative(pack.layout)) throw new Error('Invalid PuP path');
  const entries = await listZip(pack.archive);
  const selected = discoverPacks(entries).find(p => p.root === pack.root);
  if (!selected?.layouts.some(l => l.directory === pack.layout)) throw new Error('Missing PuP layout');
  const tree = entries.filter(e => e.path.toLowerCase().startsWith(pack.root + '/'));
  if (tree.some(e => !safeRelative(e.path))) throw new Error('Invalid PuP media path');
  return { tree, dedicated: tree.length === entries.length };
}

// A mixed download can include a VPX, other editions and unrelated firmware.
// Copy only this root's ZIP records. Keep compressed streams and all layouts.
export async function packArchive(pack: StoredPack) {
  const { tree, dedicated } = await checkPack(pack);
  if (dedicated) return pack.archive;
  const parts: Blob[] = [];
  const records: Uint8Array<ArrayBuffer>[] = [];
  let offset = 0;
  for (const entry of tree) {
    const record = entry.record!.slice();
    new DataView(record.buffer).setUint32(42, offset, true);
    records.push(record);
    const block = await localRecord(pack.archive, entry);
    parts.push(block);
    offset += block.size;
  }
  const directory = new Blob(records);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, records.length, true);
  end.setUint16(10, records.length, true);
  end.setUint32(12, directory.size, true);
  end.setUint32(16, offset, true);
  return new Blob([...parts, directory, end.buffer]);
}

async function localRecord(archive: Blob, entry: ZipEntry) {
  const header = new DataView(await archive.slice(entry.offset, entry.offset + 30).arrayBuffer());
  if (header.getUint32(0, true) !== 0x04034b50) throw new Error('Invalid PuP ZIP header');
  let end = entry.offset + 30 + header.getUint16(26, true) + header.getUint16(28, true) + entry.compressedSize;
  if (header.getUint16(6, true) & 8) {
    const descriptor = new DataView(await archive.slice(end, end + 4).arrayBuffer());
    end += descriptor.getUint32(0, true) === 0x08074b50 ? 16 : 12;
  }
  if (end > archive.size) throw new Error('Truncated PuP entry');
  return archive.slice(entry.offset, end);
}
