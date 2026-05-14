//! CSV parsing entry point. We accumulate chunks as raw bytes during streaming
//! upload (so the JS worker can pipe `file.stream()` through without holding
//! the whole file in JS heap), then parse once on `finish_parse`.
//!
//! Why not chunk-by-chunk parsing into the store? Because the `csv` crate's
//! `Reader<R: Read>` model is synchronous-pull, and bridging that to async
//! JS chunks would need either `csv-core`'s lower-level state machine or a
//! channel between the JS callback and a blocking reader. Doing it in one
//! shot at the end keeps the code obvious; peak memory is ~2× the file size
//! briefly, well inside the 4 GB wasm32 budget for our 100 MB target.
//!
//! Beyond the main streaming buffer this module also hosts the two helpers
//! the UI's setup step uses: `detect_delimiter` (a small heuristic over the
//! first ~50 lines) and `preview_parse` (stateless one-shot parse of a small
//! sample with a chosen `ParseOptions`).

use crate::error::MatchyError;
use crate::store::CsvStore;
use crate::types::{DetectResult, ParseOptions, Preview};

#[derive(Default)]
pub struct ParseBuffer {
    bytes: Vec<u8>,
}

impl ParseBuffer {
    pub fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    pub fn reserve(&mut self, hint: usize) {
        self.bytes.reserve(hint);
    }

    pub fn extend(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// Consume the buffer and parse into a `CsvStore`. Headers are taken
    /// from the first record after `opts.skip_lines` raw lines are dropped.
    pub fn finish(self, opts: &ParseOptions) -> Result<CsvStore, MatchyError> {
        let bytes = self.bytes;
        let trimmed = skip_n_lines(&bytes, opts.skip_lines);
        let mut rdr = csv::ReaderBuilder::new()
            .delimiter(opts.delimiter)
            .has_headers(true)
            .flexible(true) // tolerate ragged rows; we treat missing as empty
            .from_reader(trimmed);

        let headers: Vec<String> = rdr
            .headers()?
            .iter()
            .map(|s| s.to_string())
            .collect();

        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut record = csv::StringRecord::new();
        while rdr.read_record(&mut record)? {
            let row: Vec<String> = record.iter().map(|s| s.to_string()).collect();
            rows.push(row);
        }
        Ok(CsvStore::new(headers, rows))
    }
}

/// Return the slice starting just past the Nth `\n` byte. If the slice has
/// fewer than N newlines, returns `&[]` (caller sees no header, which is the
/// honest "you skipped past everything" result — better than silently giving
/// the wrong header).
pub fn skip_n_lines(bytes: &[u8], n: u32) -> &[u8] {
    if n == 0 {
        return bytes;
    }
    let mut seen = 0u32;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            seen += 1;
            if seen == n {
                return &bytes[i + 1..];
            }
        }
    }
    &[]
}

/// One-shot parse of a small byte sample using `opts`, capping the returned
/// rows at `max_rows`. Does NOT touch any global state — the worker calls
/// this on the first ~128 KB of the file to drive the live preview.
pub fn preview_parse(
    bytes: &[u8],
    opts: &ParseOptions,
    max_rows: usize,
) -> Result<Preview, MatchyError> {
    let trimmed = skip_n_lines(bytes, opts.skip_lines);
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(opts.delimiter)
        .has_headers(true)
        .flexible(true)
        .from_reader(trimmed);
    let headers: Vec<String> = rdr.headers()?.iter().map(|s| s.to_string()).collect();
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(max_rows.min(64));
    let mut record = csv::StringRecord::new();
    // We feed the reader a TRUNCATED sample, so the last record is very
    // likely cut mid-line. csv::Reader surfaces that as a parse error — for
    // the preview we just stop and return what we have so far.
    while rows.len() < max_rows {
        match rdr.read_record(&mut record) {
            Ok(true) => rows.push(record.iter().map(|s| s.to_string()).collect()),
            Ok(false) => break,
            Err(_) => break,
        }
    }
    Ok(Preview { headers, rows })
}

/// Heuristic: which single-byte delimiter best fits the first ~50 lines of
/// `bytes` after skipping `skip_lines`? Candidates are `, ; \t |`.
///
/// Score per candidate: `median_field_count / (variance + 1)`. We require
/// `median >= 2` (otherwise the file is single-column under that candidate
/// and the candidate is uninformative). Confident when the best score is at
/// least 2× the runner-up AND variance is small (<0.5). Falls back to `,`
/// with `confident=false` when nothing fits.
pub fn detect_delimiter(bytes: &[u8], skip_lines: u32) -> DetectResult {
    const CANDIDATES: [u8; 4] = [b',', b';', b'\t', b'|'];
    const SAMPLE_LINES: usize = 50;

    let sample = skip_n_lines(bytes, skip_lines);
    let lines: Vec<&[u8]> = sample
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .take(SAMPLE_LINES)
        .collect();

    if lines.len() < 2 {
        // Not enough signal — bail with the safest default.
        return DetectResult {
            delimiter: b',',
            confident: false,
        };
    }

    #[derive(Clone, Copy)]
    struct Scored {
        delim: u8,
        median: f64,
        variance: f64,
        score: f64,
    }

    let mut scored: Vec<Scored> = CANDIDATES
        .iter()
        .filter_map(|&d| {
            // Per-line field count = (unquoted occurrences of d) + 1. Track
            // a per-line in_quotes flag — quoted fields containing the
            // delimiter must not inflate the count. CSV quote-escaping (`""`
            // inside a quoted field) naturally falls out of the toggle.
            let counts: Vec<u32> = lines
                .iter()
                .map(|line| {
                    let mut in_quotes = false;
                    let mut hits: u32 = 0;
                    for &b in line.iter() {
                        if b == b'"' {
                            in_quotes = !in_quotes;
                        } else if b == d && !in_quotes {
                            hits += 1;
                        }
                    }
                    hits + 1
                })
                .collect();

            let median = median_u32(&counts);
            if median < 2.0 {
                return None;
            }
            let mean: f64 = counts.iter().map(|&c| c as f64).sum::<f64>() / counts.len() as f64;
            let variance: f64 = counts
                .iter()
                .map(|&c| {
                    let d = c as f64 - mean;
                    d * d
                })
                .sum::<f64>()
                / counts.len() as f64;
            let score = median / (variance + 1.0);
            Some(Scored {
                delim: d,
                median,
                variance,
                score,
            })
        })
        .collect();

    // Sort descending by score so [0] is the winner, [1] is runner-up.
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    let Some(best) = scored.first().copied() else {
        return DetectResult {
            delimiter: b',',
            confident: false,
        };
    };

    let runner_up = scored.get(1).copied();
    let beats_runner_up = match runner_up {
        Some(r) => best.score >= 2.0 * r.score,
        None => true, // only one candidate scored — that's a strong signal
    };
    let confident = best.median >= 2.0 && best.variance < 0.5 && beats_runner_up;

    DetectResult {
        delimiter: best.delim,
        confident,
    }
}

fn median_u32(xs: &[u32]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mut v: Vec<u32> = xs.to_vec();
    v.sort_unstable();
    let mid = v.len() / 2;
    if v.len() % 2 == 0 {
        (v[mid - 1] as f64 + v[mid] as f64) / 2.0
    } else {
        v[mid] as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(delim: u8, skip: u32) -> ParseOptions {
        ParseOptions {
            delimiter: delim,
            skip_lines: skip,
        }
    }

    #[test]
    fn parse_simple_csv() {
        let mut b = ParseBuffer::new();
        b.extend(b"name,age,city\nAlice,30,NYC\nBob,25,LA\n");
        let store = b.finish(&ParseOptions::default()).unwrap();
        assert_eq!(store.headers, vec!["name", "age", "city"]);
        assert_eq!(store.rows.len(), 2);
        assert_eq!(store.rows[0], vec!["Alice", "30", "NYC"]);
        assert_eq!(store.rows[1], vec!["Bob", "25", "LA"]);
    }

    #[test]
    fn quoted_with_commas() {
        let mut b = ParseBuffer::new();
        b.extend(b"name,note\n\"Smith, Jr.\",\"hello, world\"\n");
        let store = b.finish(&ParseOptions::default()).unwrap();
        assert_eq!(store.rows[0], vec!["Smith, Jr.", "hello, world"]);
    }

    #[test]
    fn streaming_chunks() {
        // Verify two-chunk feeding gives the same result as one-shot.
        let mut b = ParseBuffer::new();
        b.extend(b"name,age\nAli");
        b.extend(b"ce,30\nBob,25\n");
        let store = b.finish(&ParseOptions::default()).unwrap();
        assert_eq!(store.rows.len(), 2);
        assert_eq!(store.rows[0], vec!["Alice", "30"]);
    }

    // ------------- skip_n_lines -------------

    #[test]
    fn skip_n_lines_basic() {
        assert_eq!(skip_n_lines(b"a\nb\nc\n", 2), b"c\n");
    }

    #[test]
    fn skip_n_lines_zero() {
        assert_eq!(skip_n_lines(b"a\nb\n", 0), b"a\nb\n");
    }

    #[test]
    fn skip_n_lines_overshoot() {
        assert_eq!(skip_n_lines(b"a\nb\n", 5), b"");
    }

    #[test]
    fn skip_n_lines_no_trailing_newline() {
        assert_eq!(skip_n_lines(b"a\nb", 1), b"b");
    }

    // ------------- detect_delimiter -------------

    #[test]
    fn detect_delimiter_comma() {
        let r = detect_delimiter(
            b"a,b,c\n1,2,3\n4,5,6\n7,8,9\n10,11,12\n",
            0,
        );
        assert_eq!(r.delimiter, b',');
        assert!(r.confident);
    }

    #[test]
    fn detect_delimiter_semicolon() {
        let r = detect_delimiter(
            b"a;b;c\n1;2;3\n4;5;6\n7;8;9\n10;11;12\n",
            0,
        );
        assert_eq!(r.delimiter, b';');
        assert!(r.confident);
    }

    #[test]
    fn detect_delimiter_tab() {
        let r = detect_delimiter(
            b"a\tb\tc\n1\t2\t3\n4\t5\t6\n7\t8\t9\n10\t11\t12\n",
            0,
        );
        assert_eq!(r.delimiter, b'\t');
        assert!(r.confident);
    }

    #[test]
    fn detect_delimiter_pipe() {
        let r = detect_delimiter(
            b"a|b|c\n1|2|3\n4|5|6\n7|8|9\n10|11|12\n",
            0,
        );
        assert_eq!(r.delimiter, b'|');
        assert!(r.confident);
    }

    #[test]
    fn detect_delimiter_ignores_quoted_separator() {
        // The middle field on each row contains a quoted comma. The actual
        // field count per row is 3 (not 4) — the heuristic must agree.
        let r = detect_delimiter(
            b"a,b,c\n1,\"x,y\",3\n4,\"p,q\",6\n7,\"u,v\",9\n10,\"m,n\",12\n",
            0,
        );
        assert_eq!(r.delimiter, b',');
        // Low variance → confident even with quoted separators.
        assert!(r.confident);
    }

    #[test]
    fn detect_delimiter_after_skip() {
        // Three-line preamble peppered with commas; real data is tab-delimited.
        // Without skip, the heuristic sees mixed signal; with skip=3 it
        // sees a clean tab pattern.
        let input: &[u8] = b"# generated by foo, bar, baz\n\
            # version: 1, 2\n\
            # date: 2024,01,01\n\
            a\tb\tc\n\
            1\t2\t3\n\
            4\t5\t6\n\
            7\t8\t9\n";
        let r = detect_delimiter(input, 3);
        assert_eq!(r.delimiter, b'\t');
        assert!(r.confident);
    }

    #[test]
    fn detect_delimiter_unclear_falls_back() {
        // Prose with no consistent delimiter. We should not be confident.
        let r = detect_delimiter(
            b"hello there\njust some text\nnothing structured\nat all here\n",
            0,
        );
        assert!(!r.confident);
        // Specific delim isn't important when unconfident, but the contract
        // says fall back to comma so the UI form has a sane default selected.
        assert_eq!(r.delimiter, b',');
    }

    // ------------- preview_parse -------------

    #[test]
    fn preview_parse_with_skip() {
        let input = b"junk1\njunk2\nname;age\nAlice;30\n";
        let p = preview_parse(input, &opts(b';', 2), 20).unwrap();
        assert_eq!(p.headers, vec!["name", "age"]);
        assert_eq!(p.rows.len(), 1);
        assert_eq!(p.rows[0], vec!["Alice", "30"]);
    }

    #[test]
    fn preview_parse_caps_rows() {
        let mut s = String::from("a,b\n");
        for i in 0..100 {
            s.push_str(&format!("{i},{i}\n"));
        }
        let p = preview_parse(s.as_bytes(), &ParseOptions::default(), 10).unwrap();
        assert_eq!(p.rows.len(), 10);
        assert_eq!(p.headers, vec!["a", "b"]);
    }

    #[test]
    fn preview_parse_tolerates_truncated_last_record() {
        // Simulates the UI handing us the first 128 KB of a larger file: the
        // final line is almost always truncated.
        let input = b"name,age\nAlice,30\nBob,2";
        let p = preview_parse(input, &ParseOptions::default(), 20).unwrap();
        assert_eq!(p.headers, vec!["name", "age"]);
        // One complete row, then we stop at the truncated tail rather than
        // erroring. (The csv crate happens to accept "Bob,2" as a valid
        // 2-field record since flexible(true) is on, so we may see 2 rows;
        // either way we must NOT panic and must return what we got.)
        assert!(p.rows.len() >= 1);
    }

    // ------------- finish honours options -------------

    #[test]
    fn finish_respects_delimiter() {
        let mut b = ParseBuffer::new();
        b.extend(b"name|age\nAlice|30\nBob|25\n");
        let store = b.finish(&opts(b'|', 0)).unwrap();
        assert_eq!(store.headers, vec!["name", "age"]);
        assert_eq!(store.rows.len(), 2);
        assert_eq!(store.rows[0], vec!["Alice", "30"]);
    }

    #[test]
    fn finish_respects_skip_lines() {
        let mut b = ParseBuffer::new();
        b.extend(b"# header line\n# another\nname,age\nAlice,30\n");
        let store = b.finish(&opts(b',', 2)).unwrap();
        assert_eq!(store.headers, vec!["name", "age"]);
        assert_eq!(store.rows.len(), 1);
        assert_eq!(store.rows[0], vec!["Alice", "30"]);
    }
}
