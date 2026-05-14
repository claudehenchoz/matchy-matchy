//! End-to-end integration test: parse a real CSV file, run several match
//! configurations against it, and verify a postcard round-trip preserves
//! the store.

use matchy_matchy::test_api::{match_all, parse_bytes, roundtrip_store};
use matchy_matchy::test_types::{ColumnSpec, MatchOptions};

fn read_fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

#[test]
fn tiny_csv_exact_match() {
    let store = parse_bytes(&read_fixture("tiny.csv")).unwrap();
    assert_eq!(store.headers, vec!["name", "city", "sku"]);
    assert_eq!(store.row_count(), 5);

    let opts = MatchOptions {
        columns: vec![ColumnSpec { column: 0, fuzzy: false, threshold_pct: 100 }],
        first_match_only: true,
    };
    let rows = match_all(&store, &["alice".into(), "diana".into(), "ghost".into()], &opts);
    assert_eq!(rows[0].hits.len(), 1);
    assert_eq!(rows[0].hits[0].row[0], "Alice");
    assert_eq!(rows[1].hits.len(), 1);
    assert_eq!(rows[1].hits[0].row[0], "Diana");
    assert!(rows[2].hits.is_empty());
}

#[test]
fn accented_csv_normalizes() {
    let mut store = parse_bytes(&read_fixture("accented.csv")).unwrap();
    store.ensure_normalized(&[0]).unwrap();

    let opts = MatchOptions {
        columns: vec![ColumnSpec { column: 0, fuzzy: true, threshold_pct: 85 }],
        first_match_only: true,
    };
    // All ASCII queries should still hit their accented originals.
    let rows = match_all(
        &store,
        &[
            "cafe rouge".into(),
            "francois dubois".into(),
            "muller gmbh".into(),
            "celik sanayi".into(),
            "naive resume".into(),
        ],
        &opts,
    );
    for r in &rows {
        assert!(
            !r.hits.is_empty(),
            "expected match for {:?}, got none",
            r.input
        );
        assert!(r.hits[0].score_pct >= 85);
    }
}

#[test]
fn transposition_typos_match() {
    let mut store = parse_bytes(&read_fixture("transpositions.csv")).unwrap();
    store.ensure_normalized(&[0]).unwrap();
    let opts = MatchOptions {
        columns: vec![ColumnSpec { column: 0, fuzzy: true, threshold_pct: 80 }],
        first_match_only: true,
    };
    // "Anrdew" → "Andrew" is one OSA transposition; should match.
    let rows = match_all(&store, &["Anrdew Carter".into(), "Smtih Jones".into()], &opts);
    assert_eq!(rows[0].hits[0].row[0], "Andrew Carter");
    assert_eq!(rows[1].hits[0].row[0], "Smith Jones");
}

#[test]
fn store_roundtrips_via_postcard() {
    let store = parse_bytes(&read_fixture("tiny.csv")).unwrap();
    let restored = roundtrip_store(&store).unwrap();
    assert_eq!(restored.headers, store.headers);
    assert_eq!(restored.rows, store.rows);
    // Normalized cache should NOT survive the trip (by design).
    assert!(restored.normalized_cols.is_empty());
}

#[test]
fn per_column_thresholds_independent() {
    // Two columns, two thresholds — match should respect each.
    let mut store = parse_bytes(&read_fixture("transpositions.csv")).unwrap();
    store.ensure_normalized(&[0, 1]).unwrap();
    let opts = MatchOptions {
        columns: vec![
            // Loose threshold on name → "Andrw" should clear.
            ColumnSpec { column: 0, fuzzy: true, threshold_pct: 70 },
            // Tight threshold on role → only exact-like matches.
            ColumnSpec { column: 1, fuzzy: true, threshold_pct: 99 },
        ],
        first_match_only: false,
    };
    // "Andrew Cartr" — single deletion vs "Andrew Carter" (1/13 ≈ 92% similar)
    // clears 70% on name but fails 99% if it were applied.
    // "engineer" — should exact-hit the role column.
    let rows = match_all(
        &store,
        &["Andrew Cartr".into(), "engineer".into()],
        &opts,
    );
    assert!(
        rows[0].hits.iter().any(|h| h.col_idx == 0),
        "Andrew Cartr should match name col at 70% threshold (hits: {:?})",
        rows[0].hits
    );
    assert!(
        rows[1].hits.iter().any(|h| h.col_idx == 1 && h.score_pct == 100),
        "engineer should exact-hit role col (hits: {:?})",
        rows[1].hits
    );
}
