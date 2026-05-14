# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Browser-only fuzzy CSV matcher. UI is Svelte 5 + Vite (`web/`). The matching engine is Rust compiled to WebAssembly (`src/`) and runs inside a Web Worker, using `wasm-bindgen-rayon` to fan `par_iter` out across browser threads via SharedArrayBuffer. No server, no network — the file never leaves the device.

## Commands

```bash
# Rust engine — dev build (fast iteration) or release (optimised)
./build-wasm.sh dev
./build-wasm.sh release

# Frontend
cd web
npm install
npm run dev        # vite, http://localhost:5173 (serves COOP/COEP headers)
npm run check      # svelte-check / TS type-check only
npm run build      # type-check + vite build → web/dist/
npm run preview    # serve the built bundle with COOP/COEP
npm run wasm:dev   # convenience wrapper for ../build-wasm.sh dev
npm run wasm:build # convenience wrapper for ../build-wasm.sh release

# Native Rust tests (no WASM toolchain needed)
cargo test
cargo test --test integration
cargo test bounded_dl::tests::handles_transposition   # single test
```

The first dev cycle requires both `./build-wasm.sh dev` and `npm install` once; afterwards only re-run `build-wasm.sh` when Rust sources change. `wasm-pack` output lands in `web/src/workers/wasm/`, which Vite imports directly via `vite-plugin-wasm`.

## Toolchain pins (non-negotiable)

- **Nightly Rust** with `rust-src` (see `rust-toolchain.toml`). The build needs `-Z build-std=panic_abort,std` to rebuild std with `+atomics`, which only nightly + `rust-src` supports.
- **wasm-pack** must be installed against nightly: `cargo +nightly install wasm-pack --locked`.
- `.cargo/config.toml` carries the wasm32-specific `rustflags`: `+atomics,+bulk-memory,+mutable-globals` plus explicit `--shared-memory / --import-memory / --max-memory / --export=__wasm_init_tls…` link args. Don't drop the link args even though they look redundant — on recent nightlies (mid-2025+) without them, `WebAssembly.Memory` ends up non-shared and the worker fails with "could not be cloned" when wasm-bindgen-rayon postMessages it to its pool. `-Z build-std` is deliberately NOT in `.cargo/config.toml` (would force every native `cargo test` to rebuild std); it's passed at wasm-pack invocation time via env in `build-wasm.sh`.

## Architecture

### Two-process model

1. **Main thread (Svelte UI, `web/src/`)** owns DOM, file picker, and column / paste / threshold state. It speaks to the worker through `lib/workerClient.ts` using request IDs.
2. **Match worker (`web/src/workers/match.worker.ts`)** owns the WASM module, the parsed `CsvStore`, and the Dexie/IndexedDB cache. It runs the lazy init once (`init()` → `initPanicHook()` → `initThreadPool(navigator.hardwareConcurrency)`) on first message, then state-machines OpenFile / Match / Clear.
3. The wire protocol is `MainMsg`/`WorkerMsg` in `web/src/lib/protocol.ts`, which mirrors `src/types.rs` (camelCase preserved via `serde-wasm-bindgen`). Edit them together.

### WASM surface

`src/lib.rs` exposes only ~8 functions to JS: `beginParse`/`feedChunk`/`finishParse` (streaming upload), `matchValues`, `retainNormalized`, `serializeStore`/`loadStore` (IDB persistence), and `clearStore`. Engine state lives in two `OnceLock<Mutex<Option<…>>>` globals (`STORE`, `PARSE_BUF`) — not `thread_local!`, because rayon worker threads share linear memory and must read `STORE` concurrently with the host thread. The host locks the mutex once around `par_iter` to capture an immutable `&CsvStore` borrow for the whole match; workers never touch the mutex.

### Matching pipeline

`matcher::match_all` → `par_iter` over inputs → `scan_one` for each. Per `(input, cell)`:
1. Per-column `threshold_pct` translates to a max-distance budget (`bounded_dl::max_distance_for_threshold`).
2. Length-difference short-circuit.
3. `bounded_dl::bounded_dl` — Optimal String Alignment Damerau-Levenshtein with per-row-minimum early abort. Once `row_min > max`, no future cell can drop back under the budget, so the DP returns `None`. This pruning is what makes large CSVs tractable.
4. Score = `(1 - distance / max_len) * 100`. Hits are sorted score-desc so `firstMatchOnly` surfaces the best column, not the first listed.

`scan_one` requires the caller to have called `store.ensure_normalized(&fuzzy_cols)` first (asserted with `debug_assert!`) — `lib.rs::match_values` handles that under a `&mut` lock in phase 1, then re-acquires `&` for the parallel phase 2.

### Normalization

`src/normalize.rs` is `deunicode` (transliterate to ASCII: Café → cafe, 東京 → dong jing) then lowercase + whitespace collapse + trim. Exact match and fuzzy match share this single canonical form, so DL distances are commensurable across scripts. Fuzzy columns get a cached normalized vector in `CsvStore::normalized_cols` (HashMap<col_idx, Vec<String>>). Exact-only columns normalize on the fly (cheap relative to a serde round-trip).

### Persistence

Parsed stores are postcard-serialized and cached in IndexedDB via Dexie (`web/src/lib/idb.ts`), keyed by `${name}:${size}:${lastModified}`. `normalized_cols` is `#[serde(skip)]` because column selection may change between sessions and re-normalization is cheap. LRU eviction caps total cache at 500 MB.

### Deployment

The bundle in `web/dist/` only works behind COOP/COEP:

```
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

Without these, `SharedArrayBuffer` is undefined and `initThreadPool` throws. Vite dev and preview servers set them via the inline `crossOriginIsolation` plugin in `web/vite.config.ts`. Production hosts must send them too (Cloudflare/Vercel/Netlify yes, plain GitHub Pages no).

## Conventions worth respecting

- **Wire types live twice** (`src/types.rs` ↔ `web/src/lib/protocol.ts`). Keep them in sync; the Rust side uses `#[serde(rename_all = "camelCase")]`.
- **Don't add `-Z build-std` to `.cargo/config.toml`** — see toolchain note above.
- **Don't introduce `thread_local!` for engine state** — it breaks rayon's shared-memory access.
- **Caller-owns-normalization** discipline in `matcher.rs`: anything new that reads `normalized_cols` should be reachable only after `ensure_normalized`.
- Native tests run *without* the WASM target, so anything gated on `cfg(target_arch = "wasm32")` (panic hook, `init_thread_pool`) won't be exercised by `cargo test` — that's by design.
