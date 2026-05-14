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

use crate::error::MatchyError;
use crate::store::CsvStore;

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
    /// from the first record.
    pub fn finish(self) -> Result<CsvStore, MatchyError> {
        let bytes = self.bytes;
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .flexible(true) // tolerate ragged rows; we treat missing as empty
            .from_reader(bytes.as_slice());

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_simple_csv() {
        let mut b = ParseBuffer::new();
        b.extend(b"name,age,city\nAlice,30,NYC\nBob,25,LA\n");
        let store = b.finish().unwrap();
        assert_eq!(store.headers, vec!["name", "age", "city"]);
        assert_eq!(store.rows.len(), 2);
        assert_eq!(store.rows[0], vec!["Alice", "30", "NYC"]);
        assert_eq!(store.rows[1], vec!["Bob", "25", "LA"]);
    }

    #[test]
    fn quoted_with_commas() {
        let mut b = ParseBuffer::new();
        b.extend(b"name,note\n\"Smith, Jr.\",\"hello, world\"\n");
        let store = b.finish().unwrap();
        assert_eq!(store.rows[0], vec!["Smith, Jr.", "hello, world"]);
    }

    #[test]
    fn streaming_chunks() {
        // Verify two-chunk feeding gives the same result as one-shot.
        let mut b = ParseBuffer::new();
        b.extend(b"name,age\nAli");
        b.extend(b"ce,30\nBob,25\n");
        let store = b.finish().unwrap();
        assert_eq!(store.rows.len(), 2);
        assert_eq!(store.rows[0], vec!["Alice", "30"]);
    }
}
