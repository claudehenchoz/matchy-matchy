//! In-memory representation of a parsed CSV plus a lazily-built normalized
//! view of selected columns.
//!
//! - `headers`, `rows`: the original strings, exactly as parsed.
//! - `normalized_cols`: a map from CSV-column-index to a parallel `Vec<String>`
//!   of normalized cell values for every row. Populated on demand by
//!   `ensure_normalized`. We cache so that repeated matches against the same
//!   column don't re-normalize all rows.
//!
//! Only the `headers` + `rows` pair is persisted to IndexedDB (postcard).
//! `normalized_cols` is intentionally NOT serialized — column selections may
//! change between sessions, and normalization is a tiny fraction of total
//! work.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::error::MatchyError;
use crate::normalize::normalize;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct CsvStore {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Normalized column cache, keyed by CSV column index.
    /// Each entry is row-aligned with `rows`.
    #[serde(skip)]
    pub normalized_cols: HashMap<u32, Vec<String>>,
}

impl CsvStore {
    pub fn new(headers: Vec<String>, rows: Vec<Vec<String>>) -> Self {
        Self {
            headers,
            rows,
            normalized_cols: HashMap::new(),
        }
    }

    pub fn row_count(&self) -> u32 {
        self.rows.len() as u32
    }

    pub fn col_count(&self) -> usize {
        self.headers.len()
    }

    /// Ensure normalized cells exist for every column in `cols`. Idempotent:
    /// already-normalized columns are skipped.
    pub fn ensure_normalized(&mut self, cols: &[u32]) -> Result<(), MatchyError> {
        for &col in cols {
            let idx = col as usize;
            if idx >= self.col_count() {
                return Err(MatchyError::ColumnOutOfRange {
                    col: idx,
                    total: self.col_count(),
                });
            }
            if self.normalized_cols.contains_key(&col) {
                continue;
            }
            let v: Vec<String> = self
                .rows
                .iter()
                .map(|row| {
                    // Defensive: shorter rows in malformed CSVs.
                    row.get(idx).map(|s| normalize(s)).unwrap_or_default()
                })
                .collect();
            self.normalized_cols.insert(col, v);
        }
        Ok(())
    }

    /// Drop normalized caches not currently selected. Saves memory when the
    /// user changes their column selection.
    pub fn retain_normalized(&mut self, keep: &[u32]) {
        self.normalized_cols.retain(|k, _| keep.contains(k));
    }
}
