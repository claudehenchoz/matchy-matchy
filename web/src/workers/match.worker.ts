/// <reference lib="webworker" />
// The matching worker. Owns the WASM module, the parsed CSV store, and the
// IndexedDB cache. Single state machine routed by message type.
//
// Lifecycle:
//   1. First message arrives → lazy-init: load WASM, initThreadPool, install
//      panic hook. Done once per worker process.
//   2. OpenFile → check IDB cache by file key; on miss, stream `file.stream()`
//      into wasm.feedChunk, then finishParse + serializeStore + cache write.
//   3. Match → wasm.matchValues; ship MatchRow[] back to main thread.
//   4. Clear → wasm.clearStore.

import init, * as wasm from './wasm/matchy_matchy.js';
import type { MainMsg, WorkerMsg, MatchOptions } from '../lib/protocol';
import { cacheKeyFor, getCache, putCache } from '../lib/idb';

const ctx: DedicatedWorkerGlobalScope = self as any;

let inited = false;
async function ensureInit() {
  if (inited) return;
  // The first await loads the WASM binary; the second spawns rayon threads
  // via wasm-bindgen-rayon. We cap thread count at hardwareConcurrency to
  // avoid oversubscription. Some browsers report 0 → fall back to 4.
  await init();
  wasm.initPanicHook();
  const cores = (navigator.hardwareConcurrency || 4);
  await wasm.initThreadPool(cores);
  inited = true;
}

function post(msg: WorkerMsg) {
  ctx.postMessage(msg);
}

ctx.onmessage = async (e: MessageEvent<MainMsg>) => {
  const msg = e.data;
  try {
    await ensureInit();
    switch (msg.type) {
      case 'OpenFile':
        await handleOpenFile(msg.id, msg.file, msg.useCache);
        break;
      case 'Match':
        await handleMatch(msg.id, msg.inputs, msg.opts);
        break;
      case 'Clear':
        wasm.clearStore();
        post({ id: msg.id, type: 'Ready' });
        break;
    }
  } catch (err) {
    post({
      id: msg.id,
      type: 'Error',
      message: err instanceof Error ? err.message : String(err),
    });
  }
};

async function handleOpenFile(
  id: number,
  file: File,
  useCache: boolean
): Promise<void> {
  const key = cacheKeyFor(file);

  if (useCache) {
    const hit = await getCache(key);
    if (hit) {
      const summary = wasm.loadStore(hit.storeBlob) as {
        headers: string[];
        rowCount: number;
      };
      post({
        id,
        type: 'ParseDone',
        headers: summary.headers,
        rowCount: summary.rowCount,
        cacheHit: true,
      });
      return;
    }
  }

  wasm.beginParse(file.size);

  const reader = file.stream().getReader();
  let bytesRead = 0;
  let lastTick = performance.now();
  // Stream the file from disk → WASM linear memory in chunks. `file.stream()`
  // backs the ReadableStream with the on-disk file, so we never hold the
  // entire 100 MB in JS heap. Throttle progress posts to ~10/s.
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    if (value && value.length > 0) {
      wasm.feedChunk(value);
      bytesRead += value.length;
      const now = performance.now();
      if (now - lastTick > 100) {
        post({
          id,
          type: 'ParseProgress',
          bytesRead,
          totalBytes: file.size,
        });
        lastTick = now;
      }
    }
  }

  const summary = wasm.finishParse() as { headers: string[]; rowCount: number };

  // Best-effort cache write — failure here shouldn't break the match flow
  // (quota exceeded, private-mode, etc.).
  try {
    const blob = wasm.serializeStore();
    await putCache(key, {
      headers: summary.headers,
      rowCount: summary.rowCount,
      storeBlob: blob,
    });
  } catch (err) {
    console.warn('[matchy-matchy] cache write failed:', err);
  }

  post({
    id,
    type: 'ParseDone',
    headers: summary.headers,
    rowCount: summary.rowCount,
    cacheHit: false,
  });
}

async function handleMatch(
  id: number,
  inputs: string[],
  opts: MatchOptions
): Promise<void> {
  const rows = wasm.matchValues(inputs, opts) as Array<{
    input: string;
    hits: Array<{
      rowIdx: number;
      colIdx: number;
      scorePct: number;
      row: string[];
    }>;
  }>;
  post({ id, type: 'MatchDone', rows });
}
