// Build a CSV from match results and trigger a download. The output mirrors
// what the user sees in the table: input column, every CSV column for the
// matched row (empty when no match), and an optional match-% column.

import type { MatchRow } from './protocol';

export interface ExportOptions {
  headers: string[];
  fuzzy: boolean; // whether to include the match-% column
  filename?: string;
}

function escape(cell: string): string {
  if (cell.includes('"') || cell.includes(',') || cell.includes('\n')) {
    return `"${cell.replace(/"/g, '""')}"`;
  }
  return cell;
}

export function buildCsv(rows: MatchRow[], opts: ExportOptions): string {
  const headerRow = ['input', ...opts.headers, ...(opts.fuzzy ? ['match_pct'] : [])];
  const lines = [headerRow.map(escape).join(',')];
  for (const r of rows) {
    if (r.hits.length === 0) {
      const blanks = opts.headers.map(() => '');
      const tail = opts.fuzzy ? [''] : [];
      lines.push([r.input, ...blanks, ...tail].map(escape).join(','));
    } else {
      // One output row per hit so "any matching rows" is preserved.
      for (const hit of r.hits) {
        const tail = opts.fuzzy ? [String(hit.scorePct)] : [];
        lines.push([r.input, ...hit.row, ...tail].map(escape).join(','));
      }
    }
  }
  return lines.join('\n');
}

export function downloadCsv(rows: MatchRow[], opts: ExportOptions) {
  const csv = buildCsv(rows, opts);
  const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = opts.filename ?? 'matchy-matchy-results.csv';
  document.body.appendChild(a);
  a.click();
  a.remove();
  // Revoke after a tick so Safari has time to start the download.
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
