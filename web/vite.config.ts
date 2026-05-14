import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import wasm from 'vite-plugin-wasm';
import topLevelAwait from 'vite-plugin-top-level-await';

// SharedArrayBuffer (and therefore wasm-bindgen-rayon) is gated behind
// cross-origin isolation. We set COOP/COEP on every response in both dev and
// preview so the worker can spawn threads. In production the same headers
// MUST be sent by the host (Cloudflare Pages, Vercel, Netlify with headers
// rules) — see README.
function crossOriginIsolation(): Plugin {
  const setHeaders = (res: any) => {
    res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
    res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
  };
  return {
    name: 'cross-origin-isolation',
    configureServer(server) {
      server.middlewares.use((_req, res, next) => {
        setHeaders(res);
        next();
      });
    },
    configurePreviewServer(server) {
      server.middlewares.use((_req, res, next) => {
        setHeaders(res);
        next();
      });
    },
  };
}

export default defineConfig({
  plugins: [crossOriginIsolation(), svelte(), wasm(), topLevelAwait()],
  // Workers also need wasm + top-level-await support — they import the
  // wasm-pack ES module glue directly.
  worker: {
    format: 'es',
    plugins: () => [wasm(), topLevelAwait()],
  },
  // The wasm-pack output isn't an npm package; keep it out of dep
  // pre-bundling so the worker's dynamic import resolves correctly.
  optimizeDeps: {
    exclude: ['matchy-matchy'],
  },
  server: {
    port: 5173,
  },
});
