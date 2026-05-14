// IndexedDB cache for parsed CSV stores.
//
// Key derivation is `name:size:lastModified:d<delimiter>:s<skipLines>` —
// strong enough to detect "same file again" without hashing 100 MB on every
// reopen, AND distinguishes the same file parsed under different
// `ParseOptions` (delimiter / skip-lines). The stored blob is the
// postcard-serialized `CsvStore` (see Rust side `serializeStore`); we hand it
// back to WASM via `loadStore` to skip parsing entirely on a re-open.
//
// LRU-by-createdAt eviction keeps total stored bytes under 500 MB. Old
// entries from before the opts were folded into the key become unreachable
// and get swept on the next over-budget eviction.

import Dexie, { type Table } from 'dexie';
import type { ParseOptions } from './protocol';

export interface ParsedRecord {
  key: string;
  headers: string[];
  rowCount: number;
  storeBlob: Uint8Array;
  blobSize: number;
  createdAt: number;
}

const MAX_BYTES = 500 * 1024 * 1024;

class CacheDb extends Dexie {
  parsed!: Table<ParsedRecord, string>;
  constructor() {
    super('matchy-matchy');
    // Index createdAt + blobSize for eviction sweeps.
    this.version(1).stores({ parsed: '&key,createdAt,blobSize' });
  }
}

const db = new CacheDb();

// Stable per-file identity string. Used both as the base of the cache key
// and (in the worker) to detect when the live-preview sample needs reloading.
export function fileIdentityKey(file: File): string {
  return `${file.name}:${file.size}:${file.lastModified}`;
}

export function cacheKeyFor(file: File, opts: ParseOptions): string {
  return `${fileIdentityKey(file)}:d${opts.delimiter}:s${opts.skipLines}`;
}

export async function getCache(key: string): Promise<ParsedRecord | undefined> {
  return db.parsed.get(key);
}

export async function putCache(
  key: string,
  data: { headers: string[]; rowCount: number; storeBlob: Uint8Array }
): Promise<void> {
  const record: ParsedRecord = {
    key,
    headers: data.headers,
    rowCount: data.rowCount,
    storeBlob: data.storeBlob,
    blobSize: data.storeBlob.byteLength,
    createdAt: Date.now(),
  };
  await db.parsed.put(record);
  await evictOverBudget();
}

async function evictOverBudget(): Promise<void> {
  const all = await db.parsed.orderBy('createdAt').toArray();
  let total = all.reduce((s, r) => s + r.blobSize, 0);
  if (total <= MAX_BYTES) return;
  for (const r of all) {
    if (total <= MAX_BYTES) break;
    await db.parsed.delete(r.key);
    total -= r.blobSize;
  }
}
