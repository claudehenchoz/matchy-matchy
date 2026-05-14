//! Serde wire types shared with JS/TS. `#[serde(rename_all = "camelCase")]`
//! everywhere so JS sees idiomatic property names without manual mapping.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSpec {
    /// Column index into the CSV headers vector.
    pub column: u32,
    /// If false, requires byte-exact match on the normalized cell.
    pub fuzzy: bool,
    /// Minimum similarity (0..=100) for a fuzzy match to count.
    pub threshold_pct: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchOptions {
    pub columns: Vec<ColumnSpec>,
    /// When true, the per-input scan stops after the first hit (over all
    /// columns) regardless of score.
    pub first_match_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchHit {
    pub row_idx: u32,
    pub col_idx: u32,
    pub score_pct: u8,
    /// Full original CSV row. Shipped with the hit so the UI doesn't need a
    /// second round-trip into WASM to look up cells. When a single CSV row
    /// matches against multiple columns the row strings are cloned once per
    /// hit — small relative to the match work itself.
    pub row: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchRow {
    /// The pasted value (original form, not normalized).
    pub input: String,
    /// Empty when no column cleared the threshold.
    pub hits: Vec<MatchHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreSummary {
    pub headers: Vec<String>,
    pub row_count: u32,
}
