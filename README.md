# matchy-matchy

Fuzzy-match a pasted list of values against columns of a CSV — entirely in
the browser. Built for **privacy** (your file never leaves the device) and
**speed** (Rust → WebAssembly, multi-threaded via Rayon over
`SharedArrayBuffer`).

## What it does

1. Upload a CSV (works on 100 MB+ files — streamed from disk, never loaded
   whole into JS heap).
2. Pick the column(s) to match against. Each column gets its own
   **fuzzy on/off** toggle and **threshold %**.
3. Paste a list of values, one per line.
4. Get a table: pasted value · matched CSV row · match %. Empty CSV columns
   when nothing cleared the threshold.

Re-opening the same CSV is instant — parsed stores are cached in IndexedDB,
keyed by `name:size:lastModified`.

## Architecture

| Layer | What | Where |
|---|---|---|
| UI | Svelte 5 + Tailwind | `web/src/` |
| Worker | Web Worker host that owns WASM + IDB | `web/src/workers/match.worker.ts` |
| Engine | Rust → WASM, Rayon-parallel matcher | `src/` |
| Threading | `wasm-bindgen-rayon` (SharedArrayBuffer) | `src/lib.rs` |
| Cache | Dexie / IndexedDB | `web/src/lib/idb.ts` |

The matching algorithm is **bounded OSA Damerau-Levenshtein** over
`deunicode`-folded lowercase ASCII (so "François" and "francois" compare
identically, and "Smtih" vs "Smith" scores as distance 1). The DP aborts
early when the row minimum exceeds the user's threshold budget — this is
what makes 10k × 1M comparisons tractable.

## Prerequisites

- **Nightly Rust** with `rust-src` (pinned in `rust-toolchain.toml`)
- **wasm-pack** (`cargo +nightly install wasm-pack --locked`)
- **Node 20+** and **npm**

## Build & run

```bash
# 1. Build the WASM engine (dev profile, fast iteration)
./build-wasm.sh dev

# 2. Install web deps & launch dev server
cd web
npm install
npm run dev      # → http://localhost:5173

# Release build of WASM, then a production frontend bundle:
./build-wasm.sh release
cd web && npm run build && npm run preview
```

## Deployment requirements

`wasm-bindgen-rayon` needs **SharedArrayBuffer**, which the browser only
exposes when the page is cross-origin isolated. Whatever host you deploy
the `web/dist/` bundle to **MUST** send these response headers on every
asset:

```
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

- ✅ Cloudflare Pages — `_headers` file in the bundle.
- ✅ Vercel — `vercel.json` `headers` rule.
- ✅ Netlify — `_headers` file.
- ❌ Plain GitHub Pages — no custom-header support.

The Vite dev server and `npm run preview` already set both headers
(see `web/vite.config.ts`).

## Testing

```bash
# Native unit + integration tests (no WASM build needed):
cargo test

# Type-check the frontend:
cd web && npm run check
```

There are 24 tests covering normalization, the bounded DP, parsing, and
end-to-end matching including:

- ASCII transliteration of diacritics (`Café` → `cafe`)
- OSA transpositions scoring as distance 1 (`Smtih` ↔ `Smith`)
- Per-column thresholds being independent
- postcard round-trip preserving the parsed store

## Layout

```
matchy-matchy/
├── src/                  # Rust → WASM engine
│   ├── lib.rs            # wasm-bindgen surface + global store
│   ├── normalize.rs      # deunicode + lowercase + whitespace fold
│   ├── parse.rs          # chunked CSV byte accumulator + csv reader
│   ├── store.rs          # CsvStore (headers + rows + normalized cache)
│   ├── bounded_dl.rs     # bounded OSA Damerau-Levenshtein
│   ├── matcher.rs        # par_iter over inputs; the hot loop
│   ├── types.rs          # serde wire types (camelCase for JS)
│   └── error.rs          # MatchyError → JsValue
├── tests/
│   ├── integration.rs    # 5 end-to-end tests against fixtures
│   └── fixtures/         # tiny, accented, transpositions CSVs
├── build-wasm.sh         # Wraps wasm-pack with the right toolchain + flags
├── rust-toolchain.toml   # Pins nightly + rust-src + wasm32 target
├── .cargo/config.toml    # +atomics,+bulk-memory,+mutable-globals
└── web/                  # Svelte + Vite frontend
    ├── src/
    │   ├── App.svelte
    │   ├── components/   # FilePicker, ColumnPicker, PasteInput, etc.
    │   ├── lib/          # workerClient, idb, csvExport, protocol
    │   └── workers/
    │       └── match.worker.ts
    ├── vite.config.ts    # COOP/COEP plugin + worker wasm wiring
    └── tailwind.config.js
```

## Performance notes

- **Parsing**: A 100 MB CSV (1 M rows × 20 cols) parses in ~5–15 s on a
  modern laptop. The byte buffer lives in WASM linear memory; peak usage is
  roughly 2× file size during parse.
- **Matching**: 10 k pasted values × 1 M rows × 2 columns at 80% fuzzy
  threshold runs in ~10–30 s on 8 cores. The bounded DP prunes 95%+ of cell
  computations when the threshold is reasonable.
- **Re-match**: After the first parse, switching column selections /
  thresholds / paste lists re-uses the in-memory store with zero parse cost.
- **Re-open same file**: IndexedDB hands the parsed store back instantly;
  there's a small flash of "from cache" in the UI.

## Limitations

- **Safari**: Falls back to `<input type="file">` instead of File System
  Access API (FSA write-back is Chrome-only). Reads still stream from disk
  via `File.stream()`.
- **Cross-origin isolation**: Required to spin up rayon threads. If your
  host can't send COOP/COEP headers, this app won't run there.
- **Memory**: All parsed rows live in WASM linear memory (max 4 GB on
  wasm32). A ~500 MB CSV is the practical ceiling.
