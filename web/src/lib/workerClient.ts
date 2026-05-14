// Typed wrapper over postMessage to the matching worker.
//
// Each request gets a monotonically increasing `id`. The worker echoes the
// id on every reply (progress + terminal). We resolve the request's promise
// on the terminal message, and pump progress messages through a stream
// callback the caller passes in.

import type {
  MainMsg,
  WorkerMsg,
  MatchOptions,
  MatchRow,
  ParseOptions,
  CsvPreview,
} from './protocol';

interface Pending {
  resolve: (v: unknown) => void;
  reject: (e: Error) => void;
  onProgress?: (msg: WorkerMsg) => void;
}

export interface ParseProgress {
  bytesRead: number;
  totalBytes: number;
}

export class WorkerClient {
  private worker: Worker;
  private nextId = 1;
  private pending = new Map<number, Pending>();

  constructor() {
    this.worker = new Worker(
      new URL('../workers/match.worker.ts', import.meta.url),
      { type: 'module' }
    );
    this.worker.onmessage = (e: MessageEvent<WorkerMsg>) => this.handle(e.data);
    this.worker.onerror = (e) => {
      console.error('Worker error:', e);
      // Surface to every in-flight request so callers don't hang forever.
      for (const [id, p] of this.pending) {
        p.reject(new Error(`worker error: ${e.message ?? e.type}`));
        this.pending.delete(id);
      }
    };
  }

  private handle(msg: WorkerMsg) {
    const p = this.pending.get(msg.id);
    if (!p) return;
    if (msg.type === 'Error') {
      p.reject(new Error(msg.message));
      this.pending.delete(msg.id);
      return;
    }
    if (msg.type === 'ParseProgress') {
      p.onProgress?.(msg);
      return;
    }
    if (
      msg.type === 'Ready' ||
      msg.type === 'ParseDone' ||
      msg.type === 'PreviewDone' ||
      msg.type === 'MatchDone'
    ) {
      p.resolve(msg);
      this.pending.delete(msg.id);
    }
  }

  // Build + post a MainMsg with a fresh id. We accept `MainMsg` minus the
  // `id` field as a generic record because TS can't distribute a discriminated
  // union through `Omit` here — every caller already constructs the full
  // payload anyway and we just stamp the id on.
  private send<T>(
    msg: { type: MainMsg['type'] } & Record<string, unknown>,
    onProgress?: (m: WorkerMsg) => void
  ): Promise<T> {
    const id = this.nextId++;
    const full = { id, ...msg } as unknown as MainMsg;
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, {
        resolve: resolve as (v: unknown) => void,
        reject,
        onProgress,
      });
      this.worker.postMessage(full);
    });
  }

  async open(
    file: File,
    useCache: boolean,
    opts: ParseOptions,
    onProgress?: (p: ParseProgress) => void
  ): Promise<{ headers: string[]; rowCount: number; cacheHit: boolean }> {
    const reply = await this.send<
      Extract<WorkerMsg, { type: 'ParseDone' }>
    >({ type: 'OpenFile', file, useCache, opts }, (m) => {
      if (m.type === 'ParseProgress') {
        onProgress?.({ bytesRead: m.bytesRead, totalBytes: m.totalBytes });
      }
    });
    return {
      headers: reply.headers,
      rowCount: reply.rowCount,
      cacheHit: reply.cacheHit,
    };
  }

  // Stateless one-shot preview. `opts: null` asks the worker to run
  // auto-detect first and pick the delimiter itself; callers pass an
  // explicit `ParseOptions` from the live setup form on every change.
  async preview(
    file: File,
    opts: ParseOptions | null
  ): Promise<{
    preview: CsvPreview;
    detectedDelimiter: number;
    confident: boolean;
    effectiveOpts: ParseOptions;
  }> {
    const reply = await this.send<
      Extract<WorkerMsg, { type: 'PreviewDone' }>
    >({ type: 'Preview', file, opts });
    return {
      preview: reply.preview,
      detectedDelimiter: reply.detectedDelimiter,
      confident: reply.confident,
      effectiveOpts: reply.effectiveOpts,
    };
  }

  async match(
    inputs: string[],
    opts: MatchOptions
  ): Promise<MatchRow[]> {
    const reply = await this.send<Extract<WorkerMsg, { type: 'MatchDone' }>>({
      type: 'Match',
      inputs,
      opts,
    });
    return reply.rows;
  }

  async clear(): Promise<void> {
    await this.send<Extract<WorkerMsg, { type: 'Ready' }>>({ type: 'Clear' });
  }

  terminate() {
    this.worker.terminate();
  }
}
