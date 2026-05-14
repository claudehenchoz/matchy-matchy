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

// ---------- main → worker ----------

export type MainMsg =
  | { id: number; type: 'OpenFile'; file: File; useCache: boolean }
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
  | { id: number; type: 'MatchDone'; rows: MatchRow[] }
  | { id: number; type: 'Error'; message: string };
