/// <reference lib="webworker" />
// The matching worker. Owns the WASM module, the parsed CSV store, and the
// IndexedDB cache. Single state machine routed by message type.
//
// Lifecycle:
//   1. First message arrives → lazy-init: load WASM, initThreadPool, install
//      panic hook. Done once per worker process.
//   2. Preview → load (or reuse) the first ~128 KB of the file; optionally
//      run wasm.detectDelimiter; run wasm.previewParse and ship a sample.
//      Stateless — never touches the global store.
//   3. OpenFile → check IDB cache by (file id + opts); on miss, stream
//      `file.stream()` into wasm.feedChunk, then finishParse(opts) +
//      serializeStore + cache write.
//   4. Match → wasm.matchValues; ship MatchRow[] back to main thread.
//   5. Clear → wasm.clearStore; drop the preview-sample cache.

import init, * as wasm from './wasm/matchy_matchy.js';
import type {
  MainMsg,
  WorkerMsg,
  MatchOptions,
  ParseOptions,
  CsvPreview,
  DetectResult,
} from '../lib/protocol';
import { cacheKeyFor, fileIdentityKey, getCache, putCache } from '../lib/idb';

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

// ---------- preview sample cache ----------
// The setup step re-issues a Preview on every debounced config change. We
// keep the first 128 KB of the picked file in memory so those round-trips
// don't re-touch disk. Keyed by file identity (name+size+lastModified).
const PREVIEW_SAMPLE_BYTES = 128 * 1024;
let previewFileKey: string | null = null;
let previewSample: Uint8Array | null = null;

async function loadPreviewSample(file: File): Promise<Uint8Array> {
  const key = fileIdentityKey(file);
  if (key === previewFileKey && previewSample) return previewSample;
  const slice = file.slice(0, PREVIEW_SAMPLE_BYTES);
  const buf = new Uint8Array(await slice.arrayBuffer());
  previewFileKey = key;
  previewSample = buf;
  return buf;
}

ctx.onmessage = async (e: MessageEvent<MainMsg>) => {
  const msg = e.data;
  try {
    await ensureInit();
    switch (msg.type) {
      case 'OpenFile':
        await handleOpenFile(msg.id, msg.file, msg.useCache, msg.opts);
        break;
      case 'Preview':
        await handlePreview(msg.id, msg.file, msg.opts);
        break;
      case 'Match':
        await handleMatch(msg.id, msg.inputs, msg.opts);
        break;
      case 'Clear':
        wasm.clearStore();
        previewFileKey = null;
        previewSample = null;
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

async function handlePreview(
  id: number,
  file: File,
  opts: ParseOptions | null
): Promise<void> {
  const sample = await loadPreviewSample(file);
  // Auto-detect runs after `skipLines` (so a metadata preamble doesn't
  // pollute the heuristic) — that holds whether opts is null (initial pick)
  // or user-supplied (so the "detected: X" badge stays meaningful as the
  // user adjusts skip-lines).
  const det = wasm.detectDelimiter(
    sample,
    opts?.skipLines ?? 0
  ) as DetectResult;
  const effective: ParseOptions =
    opts ?? { delimiter: det.delimiter, skipLines: 0 };
  const preview = wasm.previewParse(sample, effective) as CsvPreview;
  post({
    id,
    type: 'PreviewDone',
    preview,
    detectedDelimiter: det.delimiter,
    confident: det.confident,
    effectiveOpts: effective,
  });
}

async function handleOpenFile(
  id: number,
  file: File,
  useCache: boolean,
  opts: ParseOptions
): Promise<void> {
  const key = cacheKeyFor(file, opts);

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

  const summary = wasm.finishParse(opts) as { headers: string[]; rowCount: number };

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
