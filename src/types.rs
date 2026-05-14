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

/// CSV parsing knobs. The two things a user might want to tweak before we
/// commit to parsing the whole file: which byte separates fields, and how
/// many junk lines to skip before the header row.
///
/// `delimiter` is a single byte — the `csv` crate only supports single-byte
/// delimiters, and the JS side projects a small `{ comma, semicolon, tab,
/// pipe, custom }` enum onto this number.
///
/// `skip_lines` is RAW newline-counting, not csv-record skipping. That's the
/// right call for metadata preludes (a `# comment\n` header would confuse a
/// record-based skip because it may carry stray quotes).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParseOptions {
    pub delimiter: u8,
    pub skip_lines: u32,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            delimiter: b',',
            skip_lines: 0,
        }
    }
}

/// Result of a stateless preview parse — headers + a small sample of rows,
/// nothing installed in the global store. Used to power the UI's live
/// "what would this file look like?" table during the setup step.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// Output of `detect_delimiter`. `confident` controls whether the UI gets
/// to skip the setup step — see `parse::detect_delimiter` for the rules.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectResult {
    pub delimiter: u8,
    pub confident: bool,
}
