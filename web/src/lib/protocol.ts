// Wire types shared between the main thread and the matching worker.
// Mirrors `src/types.rs` on the Rust side (camelCase preserved).

export interface ColumnSpec {
  column: number;
  fuzzy: boolean;
  thresholdPct: number;
}

export interface MatchOptions {
  columns: ColumnSpec[];
  firstMatchOnly: boolean;
}

export interface MatchHit {
  rowIdx: number;
  colIdx: number;
  scorePct: number;
  row: string[];
}

export interface MatchRow {
  input: string;
  hits: MatchHit[];
}

// CSV parsing knobs. `delimiter` is the raw byte value (e.g. 44 for ',')
// because Rust's `csv` crate works in single bytes; the UI projects a small
// enum (comma / semicolon / tab / pipe / custom) onto this number.
export interface ParseOptions {
  delimiter: number;
  skipLines: number;
}

export interface CsvPreview {
  headers: string[];
  rows: string[][];
}

export interface DetectResult {
  delimiter: number;
  confident: boolean;
}

// Common delimiter byte codes — not on the wire, just a TS-side convenience
// for the UI to compare against `DetectResult.delimiter`.
export const DELIM = {
  comma: 44,
  semicolon: 59,
  tab: 9,
  pipe: 124,
} as const;

// ---------- main → worker ----------

export type MainMsg =
  | {
      id: number;
      type: 'OpenFile';
      file: File;
      useCache: boolean;
      opts: ParseOptions;
    }
  // `opts: null` asks the worker to run auto-detect and pick its own opts;
  // pass an explicit value to drive the live preview as the user tweaks.
  | { id: number; type: 'Preview'; file: File; opts: ParseOptions | null }
  | { id: number; type: 'Match'; inputs: string[]; opts: MatchOptions }
  | { id: number; type: 'Clear' };

// ---------- worker → main ----------

export type WorkerMsg =
  | { id: number; type: 'Ready' }
  | {
      id: number;
      type: 'ParseProgress';
      bytesRead: number;
      totalBytes: number;
    }
  | {
      id: number;
      type: 'ParseDone';
      headers: string[];
      rowCount: number;
      cacheHit: boolean;
    }
  | {
      id: number;
      type: 'PreviewDone';
      preview: CsvPreview;
      // What the heuristic suggested (may or may not match `effectiveOpts`,
      // since the user can override). UI shows it as a badge.
      detectedDelimiter: number;
      confident: boolean;
      // What the worker actually used for this preview round (= the user's
      // current selection, or the detected opts on the initial null call).
      effectiveOpts: ParseOptions;
    }
  | { id: number; type: 'MatchDone'; rows: MatchRow[] }
  | { id: number; type: 'Error'; message: string };
