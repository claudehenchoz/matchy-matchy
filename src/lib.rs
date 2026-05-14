//! WASM entry points exposed to JS.
//!
//! State lives in two globals behind `Mutex`es:
//!   * `STORE` — the parsed `CsvStore`.
//!   * `PARSE_BUF` — the in-progress byte accumulator during file upload.
//!
//! We use `std::sync::Mutex` (not `thread_local!`) because rayon's worker
//! threads — backed by Web Workers on wasm32 — share linear memory and need
//! to read the store concurrently with the host thread. `OnceLock` gives us
//! lazy init without an unsafe `static mut`.
//!
//! Threading model: `match_values` locks the mutex once, captures a `&CsvStore`
//! for the duration of `par_iter`, and unlocks on return. Worker threads
//! never touch the mutex — they only read through the borrowed reference.

use std::sync::{Mutex, OnceLock};
use wasm_bindgen::prelude::*;

pub mod bounded_dl;
pub mod error;
pub mod matcher;
pub mod normalize;
pub mod parse;
pub mod store;
pub mod types;

use error::MatchyError;
use parse::ParseBuffer;
use store::CsvStore;
use types::{MatchOptions, MatchRow, StoreSummary};

// Convenience integration-test helpers. Not part of the JS surface — those
// require `#[wasm_bindgen]`. Marked `doc(hidden)` so they don't bloat docs.
#[doc(hidden)]
pub mod test_api {
    use super::*;
    pub use crate::matcher::match_all;
    pub use crate::store::CsvStore;

    /// One-shot parse of an in-memory CSV byte buffer with default options
    /// (comma delimiter, no skipped lines). Wire-level callers go through
    /// `finishParse` and pass explicit `ParseOptions`.
    pub fn parse_bytes(bytes: &[u8]) -> Result<CsvStore, MatchyError> {
        let mut pb = ParseBuffer::new();
        pb.extend(bytes);
        pb.finish(&crate::types::ParseOptions::default())
    }

    /// Postcard round-trip, mirroring `serializeStore` + `loadStore`.
    pub fn roundtrip_store(s: &CsvStore) -> Result<CsvStore, MatchyError> {
        let bytes = postcard::to_allocvec(s)?;
        Ok(postcard::from_bytes(&bytes)?)
    }
}

#[doc(hidden)]
pub mod test_types {
    pub use crate::types::*;
}

// Re-export rayon's thread-pool initializer from wasm-bindgen-rayon. JS MUST
// `await initThreadPool(navigator.hardwareConcurrency)` once before calling
// any function that uses par_iter (i.e. matchValues).
#[cfg(target_arch = "wasm32")]
pub use wasm_bindgen_rayon::init_thread_pool;

static STORE: OnceLock<Mutex<Option<CsvStore>>> = OnceLock::new();
static PARSE_BUF: OnceLock<Mutex<Option<ParseBuffer>>> = OnceLock::new();

fn store_lock() -> &'static Mutex<Option<CsvStore>> {
    STORE.get_or_init(|| Mutex::new(None))
}
fn parse_lock() -> &'static Mutex<Option<ParseBuffer>> {
    PARSE_BUF.get_or_init(|| Mutex::new(None))
}

/// Install a panic hook that pipes Rust panics through to the JS console.
/// Call this once at worker startup; calling it more than once is a no-op.
#[wasm_bindgen(js_name = initPanicHook)]
pub fn init_panic_hook() {
    #[cfg(target_arch = "wasm32")]
    console_error_panic_hook::set_once();
}

/// Reset the parse buffer. `sizeHint` is a best-effort `reserve()` to skip
/// reallocations during chunk feeding.
#[wasm_bindgen(js_name = beginParse)]
pub fn begin_parse(size_hint: usize) {
    let mut guard = parse_lock().lock().unwrap();
    let mut pb = ParseBuffer::new();
    pb.reserve(size_hint);
    *guard = Some(pb);
}

/// Append a chunk of raw CSV bytes. Caller streams the whole file through
/// this; we accumulate into wasm linear memory.
#[wasm_bindgen(js_name = feedChunk)]
pub fn feed_chunk(bytes: &[u8]) -> Result<u32, MatchyError> {
    let mut guard = parse_lock().lock().unwrap();
    let pb = guard
        .as_mut()
        .ok_or_else(|| MatchyError::Parse("beginParse not called".into()))?;
    pb.extend(bytes);
    Ok(pb.byte_len() as u32)
}

/// Consume the parse buffer, parse all rows under the supplied options, and
/// install the resulting store. Returns `{ headers, rowCount }`. `opts` is a
/// `ParseOptions` (delimiter + skipLines).
#[wasm_bindgen(js_name = finishParse)]
pub fn finish_parse(opts: JsValue) -> Result<JsValue, MatchyError> {
    let opts: types::ParseOptions = serde_wasm_bindgen::from_value(opts)?;
    let pb = parse_lock()
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| MatchyError::Parse("beginParse not called".into()))?;
    let new_store = pb.finish(&opts)?;
    let summary = StoreSummary {
        headers: new_store.headers.clone(),
        row_count: new_store.row_count(),
    };
    *store_lock().lock().unwrap() = Some(new_store);
    Ok(serde_wasm_bindgen::to_value(&summary)?)
}

/// Stateless preview: given a small byte sample and `ParseOptions`, return
/// `{ headers, rows }` capped at 20 rows. Does NOT install a store — this
/// powers the UI's live setup-step table without disturbing any cached parse.
#[wasm_bindgen(js_name = previewParse)]
pub fn preview_parse_js(bytes: &[u8], opts: JsValue) -> Result<JsValue, MatchyError> {
    let opts: types::ParseOptions = serde_wasm_bindgen::from_value(opts)?;
    let preview = parse::preview_parse(bytes, &opts, 20)?;
    Ok(serde_wasm_bindgen::to_value(&preview)?)
}

/// Heuristic delimiter detection on a small sample. Returns the best of
/// `, ; \t |` plus a `confident` flag the UI uses to decide whether the
/// setup step can be skipped entirely. See `parse::detect_delimiter`.
#[wasm_bindgen(js_name = detectDelimiter)]
pub fn detect_delimiter_js(bytes: &[u8], skip_lines: u32) -> Result<JsValue, MatchyError> {
    let result = parse::detect_delimiter(bytes, skip_lines);
    Ok(serde_wasm_bindgen::to_value(&result)?)
}

/// Run a match. `inputs` is `string[]` (the pasted values, original form),
/// `opts` is `MatchOptions`. Returns `MatchRow[]` aligned 1:1 with inputs.
#[wasm_bindgen(js_name = matchValues)]
pub fn match_values(inputs: JsValue, opts: JsValue) -> Result<JsValue, MatchyError> {
    let inputs: Vec<String> = serde_wasm_bindgen::from_value(inputs)?;
    let opts: MatchOptions = serde_wasm_bindgen::from_value(opts)?;

    // Phase 1: build any missing normalized-column caches (needs &mut).
    let fuzzy_cols: Vec<u32> = opts
        .columns
        .iter()
        .filter(|c| c.fuzzy)
        .map(|c| c.column)
        .collect();
    if !fuzzy_cols.is_empty() {
        let mut guard = store_lock().lock().unwrap();
        let s = guard.as_mut().ok_or(MatchyError::NoStore)?;
        s.ensure_normalized(&fuzzy_cols)?;
    }

    // Phase 2: read-only match. The lock is held for the duration of
    // par_iter; that's fine because we want a coherent view anyway.
    let guard = store_lock().lock().unwrap();
    let s = guard.as_ref().ok_or(MatchyError::NoStore)?;
    let rows: Vec<MatchRow> = matcher::match_all(s, &inputs, &opts);
    Ok(serde_wasm_bindgen::to_value(&rows)?)
}

/// Drop normalized caches for columns no longer needed. Pure memory hygiene.
#[wasm_bindgen(js_name = retainNormalized)]
pub fn retain_normalized(cols: JsValue) -> Result<(), MatchyError> {
    let cols: Vec<u32> = serde_wasm_bindgen::from_value(cols)?;
    let mut guard = store_lock().lock().unwrap();
    if let Some(s) = guard.as_mut() {
        s.retain_normalized(&cols);
    }
    Ok(())
}

/// Postcard-serialize the parsed store for IndexedDB persistence.
/// We do NOT include normalized columns — those rebuild quickly and depend
/// on the user's column selection, which may change between sessions.
#[wasm_bindgen(js_name = serializeStore)]
pub fn serialize_store() -> Result<Vec<u8>, MatchyError> {
    let guard = store_lock().lock().unwrap();
    let s = guard.as_ref().ok_or(MatchyError::NoStore)?;
    Ok(postcard::to_allocvec(s)?)
}

/// Inverse of `serializeStore`: install a previously-cached store.
#[wasm_bindgen(js_name = loadStore)]
pub fn load_store(bytes: &[u8]) -> Result<JsValue, MatchyError> {
    let new_store: CsvStore = postcard::from_bytes(bytes)?;
    let summary = StoreSummary {
        headers: new_store.headers.clone(),
        row_count: new_store.row_count(),
    };
    *store_lock().lock().unwrap() = Some(new_store);
    Ok(serde_wasm_bindgen::to_value(&summary)?)
}

/// Drop the store and any in-flight parse buffer. Frees linear memory.
#[wasm_bindgen(js_name = clearStore)]
pub fn clear_store() {
    *store_lock().lock().unwrap() = None;
    *parse_lock().lock().unwrap() = None;
}
