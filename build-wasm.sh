#!/usr/bin/env bash
# Build the WASM artifact for the browser worker.
#
# Why the extra flags:
#   * `-Z build-std=panic_abort,std` — wasm-bindgen-rayon needs std rebuilt
#     with the +atomics target feature; only nightly + build-std can do that.
#   * `--target web` — emit ES module glue importable from the worker via
#     vite-plugin-wasm.
#   * `--out-dir web/src/workers/wasm` — drop output where Vite expects it.
set -euo pipefail
cd "$(dirname "$0")"

MODE="${1:-dev}"
case "$MODE" in
  dev)     PROFILE_FLAG="--dev"     ;;
  release) PROFILE_FLAG="--release" ;;
  *) echo "usage: $0 [dev|release]" >&2; exit 2 ;;
esac

# wasm-pack runs cargo underneath; the unstable -Z is forwarded via env.
RUSTUP_TOOLCHAIN=nightly \
CARGO_UNSTABLE_BUILD_STD="panic_abort,std" \
wasm-pack build "$PROFILE_FLAG" \
  --target web \
  --out-dir web/src/workers/wasm \
  --out-name matchy_matchy
