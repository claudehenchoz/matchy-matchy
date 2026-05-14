# ---- Stage 1: build the WASM engine ----
FROM rustlang/rust:nightly-bookworm AS wasm-builder

# rust-src is needed for -Z build-std (rebuilds std with +atomics)
RUN rustup component add rust-src --toolchain nightly && \
    rustup target add wasm32-unknown-unknown --toolchain nightly

# wasm-pack pinned against nightly, matching CLAUDE.md
RUN cargo install wasm-pack --locked

WORKDIR /src
COPY Cargo.toml Cargo.lock* ./
COPY rust-toolchain.toml ./
COPY .cargo ./.cargo
COPY src ./src
COPY tests ./tests
COPY build-wasm.sh ./
RUN chmod +x build-wasm.sh

# Pre-create the output dir so wasm-pack drops files where Vite expects them
RUN mkdir -p web/src/workers/wasm
RUN ./build-wasm.sh release

# ---- Stage 2: build the Svelte frontend ----
FROM node:20-bookworm-slim AS web-builder

WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci

# Copy the WASM artefacts from stage 1 into the location Vite imports from
COPY --from=wasm-builder /src/web/src/workers/wasm ./src/workers/wasm

COPY web/ ./
RUN npm run build

# ---- Stage 3: static runtime ----
# We don't actually run a server in this image — Caddy serves the dist/
# directory directly via a bind mount. This stage just makes the built
# bundle easy to extract via a named volume.
FROM alpine:3.20 AS dist
RUN mkdir -p /dist
COPY --from=web-builder /app/web/dist /dist
CMD ["sh", "-c", "echo 'This image just holds the static bundle.'; sleep infinity"]
