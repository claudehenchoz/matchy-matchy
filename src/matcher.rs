//! The hot loop.
//!
//! For every pasted input we scan every row of every selected column. The
//! scan is read-only against the `CsvStore`, so we drive it with
//! `rayon::par_iter` over the inputs and let work-stealing balance load
//! across browser threads (via `wasm-bindgen-rayon` on the wasm32 target).
//!
//! Per `(input, cell)` we run:
//!   1. Per-column threshold → translate to a max-distance budget.
//!   2. Length-difference short-circuit.
//!   3. `bounded_dl` with the budget; aborts the DP early on overshoot.
//!   4. Score = (1 - distance / max_len) * 100; gate against threshold.
//!
//! Per-input hits are sorted by score desc (stable) so the "first match
//! only" output reflects the best column for that input, not the first
//! column listed.

use rayon::prelude::*;

use crate::bounded_dl::{bounded_dl, max_distance_for_threshold, score_pct};
use crate::normalize::normalize;
use crate::store::CsvStore;
use crate::types::{MatchHit, MatchOptions, MatchRow};

/// Run the matcher over all `inputs` and return per-input result rows.
pub fn match_all(store: &CsvStore, inputs: &[String], opts: &MatchOptions) -> Vec<MatchRow> {
    // Pre-resolve which columns need fuzzy treatment so each input scan
    // doesn't re-check the bool in the inner loop.
    let fuzzy_cols: Vec<u32> = opts
        .columns
        .iter()
        .filter(|c| c.fuzzy)
        .map(|c| c.column)
        .collect();
    // Sanity: caller is expected to have called `store.ensure_normalized(fuzzy_cols)`
    // before invoking match_all. We don't take `&mut self` here so it can be
    // shared across threads.
    debug_assert!(
        fuzzy_cols.iter().all(|c| store.normalized_cols.contains_key(c)),
        "matcher.rs: caller must ensure_normalized() for all fuzzy columns first"
    );

    inputs
        .par_iter()
        .map(|raw| scan_one(store, raw, opts))
        .collect()
}

fn scan_one(store: &CsvStore, raw_input: &str, opts: &MatchOptions) -> MatchRow {
    let q_norm = normalize(raw_input);
    let q_chars: Vec<char> = q_norm.chars().collect();
    let q_len = q_chars.len();
    let mut hits: Vec<MatchHit> = Vec::new();

    'rows: for row_idx in 0..store.rows.len() {
        let row = &store.rows[row_idx];
        for spec in &opts.columns {
            let col_usize = spec.column as usize;
            if col_usize >= store.headers.len() {
                continue;
            }
            if spec.fuzzy {
                let Some(cells) = store.normalized_cols.get(&spec.column) else {
                    continue;
                };
                let cell = match cells.get(row_idx) {
                    Some(s) => s,
                    None => continue,
                };
                let cell_chars: Vec<char> = cell.chars().collect();
                let cell_len = cell_chars.len();
                let max_dist = max_distance_for_threshold(spec.threshold_pct, q_len, cell_len);
                if q_len.abs_diff(cell_len) > max_dist {
                    continue;
                }
                if let Some(dist) = bounded_dl(&q_chars, &cell_chars, max_dist) {
                    let score = score_pct(dist, q_len, cell_len);
                    if score >= spec.threshold_pct {
                        hits.push(MatchHit {
                            row_idx: row_idx as u32,
                            col_idx: spec.column,
                            score_pct: score,
                            row: row.clone(),
                        });
                        if opts.first_match_only {
                            break 'rows;
                        }
                    }
                }
            } else {
                // Exact path. Normalize the cell on the fly — we deliberately
                // don't cache here since exact-only columns are usually a
                // small minority and re-normalization is cheap relative to
                // a parsed-CSV roundtrip.
                let cell_raw = row.get(col_usize).map(String::as_str).unwrap_or("");
                let cell_norm = normalize(cell_raw);
                if cell_norm == q_norm {
                    hits.push(MatchHit {
                        row_idx: row_idx as u32,
                        col_idx: spec.column,
                        score_pct: 100,
                        row: row.clone(),
                    });
                    if opts.first_match_only {
                        break 'rows;
                    }
                }
            }
        }
    }

    // Sort best-first so "first match only" surfaces the best column,
    // and so the UI can display rows in confidence order.
    hits.sort_by(|a, b| b.score_pct.cmp(&a.score_pct));

    MatchRow {
        input: raw_input.to_string(),
        hits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ColumnSpec;

    fn store() -> CsvStore {
        CsvStore::new(
            vec!["name".into(), "city".into()],
            vec![
                vec!["Alice".into(), "Paris".into()],
                vec!["Bob".into(), "London".into()],
                vec!["François".into(), "Lyon".into()],
                vec!["Andrew".into(), "Berlin".into()],
            ],
        )
    }

    #[test]
    fn exact_match_via_normalization() {
        let s = store();
        let opts = MatchOptions {
            columns: vec![ColumnSpec { column: 0, fuzzy: false, threshold_pct: 100 }],
            first_match_only: false,
        };
        let r = match_all(&s, &["alice".into(), "francois".into(), "xyz".into()], &opts);
        assert_eq!(r[0].hits.len(), 1);
        assert_eq!(r[0].hits[0].row_idx, 0);
        // "francois" should match "François" through normalization.
        assert_eq!(r[1].hits.len(), 1);
        assert_eq!(r[1].hits[0].row_idx, 2);
        assert!(r[2].hits.is_empty());
    }

    #[test]
    fn fuzzy_handles_transposition() {
        let mut s = store();
        s.ensure_normalized(&[0]).unwrap();
        let opts = MatchOptions {
            columns: vec![ColumnSpec { column: 0, fuzzy: true, threshold_pct: 80 }],
            first_match_only: true,
        };
        let r = match_all(&s, &["Anrdew".into()], &opts);
        assert_eq!(r[0].hits.len(), 1);
        assert_eq!(r[0].hits[0].row_idx, 3);
        assert!(r[0].hits[0].score_pct >= 80);
    }

    #[test]
    fn first_match_only_stops_early() {
        let mut s = store();
        s.ensure_normalized(&[0, 1]).unwrap();
        let opts = MatchOptions {
            columns: vec![
                ColumnSpec { column: 0, fuzzy: true, threshold_pct: 50 },
                ColumnSpec { column: 1, fuzzy: true, threshold_pct: 50 },
            ],
            first_match_only: true,
        };
        // Loose threshold ⇒ many possible hits, but first_match_only caps at 1.
        let r = match_all(&s, &["alice".into()], &opts);
        assert_eq!(r[0].hits.len(), 1);
    }
}
