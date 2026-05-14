<script lang="ts">
  // Configure-CSV-parsing step. Shown between file pick and full parse, but
  // only when the auto-detect heuristic isn't sure — or when the user comes
  // back from the ready phase via the "Configure parsing" link.
  //
  // Drives a live preview: every change to the form is debounced (150 ms),
  // a fresh wasm.previewParse is run on the first 128 KB of the file (the
  // worker caches that slice across calls), and the table re-renders. A
  // request counter discards stale replies so rapid radio toggling can't
  // leave the UI showing yesterday's preview.

  import type { WorkerClient } from '../lib/workerClient';
  import type { ParseOptions, CsvPreview, DetectResult } from '../lib/protocol';
  import { DELIM } from '../lib/protocol';

  interface Props {
    file: File;
    initialOpts: ParseOptions;
    client: WorkerClient;
    onconfirm: (opts: ParseOptions) => void;
    oncancel: () => void;
  }
  let { file, initialOpts, client, onconfirm, oncancel }: Props = $props();

  // `opts.delimiter` is the byte we send to WASM; `mode` is the UI projection
  // (radio group). The two known-delimiter tables below feed both the byte
  // ↔ mode conversion and the radio render loop, so adding a delimiter is a
  // one-line change.
  type Mode = 'comma' | 'semicolon' | 'tab' | 'pipe' | 'custom';

  const KNOWN_DELIMS = [
    { mode: 'comma' as const, byte: DELIM.comma, label: 'Comma', symbol: ',' },
    { mode: 'semicolon' as const, byte: DELIM.semicolon, label: 'Semicolon', symbol: ';' },
    { mode: 'tab' as const, byte: DELIM.tab, label: 'Tab', symbol: '\\t' },
    { mode: 'pipe' as const, byte: DELIM.pipe, label: 'Pipe', symbol: '|' },
  ];

  function byteToMode(b: number): Mode {
    return KNOWN_DELIMS.find((d) => d.byte === b)?.mode ?? 'custom';
  }

  function modeLabel(b: number): string {
    return KNOWN_DELIMS.find((d) => d.byte === b)?.label ?? `0x${b.toString(16)}`;
  }

  // We deliberately seed local state from `initialOpts` once — the parent
  // re-mounts this component (via the `{#if phase === 'previewing'}` block)
  // whenever it wants to push a new starting configuration, so reactivity
  // on the prop would be wrong.
  /* svelte-ignore state_referenced_locally */
  let opts = $state<ParseOptions>({ ...initialOpts });
  /* svelte-ignore state_referenced_locally */
  let mode = $state<Mode>(byteToMode(initialOpts.delimiter));
  /* svelte-ignore state_referenced_locally */
  let customChar = $state<string>(
    byteToMode(initialOpts.delimiter) === 'custom'
      ? String.fromCharCode(initialOpts.delimiter)
      : ''
  );

  let preview = $state<CsvPreview | null>(null);
  let detection = $state<DetectResult | null>(null);
  let loading = $state(true);
  let errorMsg = $state<string | null>(null);

  // Bump on every issued request; ignore replies whose seq is no longer the
  // latest. Without this, the slow first call (cold WASM) can land after a
  // later quick call and overwrite the right preview with a stale one.
  let reqSeq = 0;
  let firstRun = true;

  function setMode(next: Mode) {
    mode = next;
    if (next === 'custom') {
      // If the user picks Custom while the input is empty, keep the current
      // byte until they type something — the radio change shouldn't blank
      // out the preview.
      if (customChar.length === 1) {
        const code = customChar.charCodeAt(0);
        if (code > 0 && code < 128) opts.delimiter = code;
      }
    } else {
      opts.delimiter = KNOWN_DELIMS.find((d) => d.mode === next)!.byte;
    }
  }

  function setCustomChar(s: string) {
    customChar = s.slice(0, 1);
    if (customChar.length === 1) {
      const code = customChar.charCodeAt(0);
      if (code > 0 && code < 128) {
        mode = 'custom';
        opts.delimiter = code;
      }
    }
  }

  async function runPreview(snap: ParseOptions) {
    const mySeq = ++reqSeq;
    loading = true;
    try {
      const r = await client.preview(file, snap);
      if (mySeq !== reqSeq) return;
      preview = r.preview;
      detection = { delimiter: r.detectedDelimiter, confident: r.confident };
      errorMsg = null;
    } catch (err) {
      if (mySeq !== reqSeq) return;
      errorMsg = err instanceof Error ? err.message : String(err);
      preview = null;
    } finally {
      if (mySeq === reqSeq) loading = false;
    }
  }

  // Debounced live preview. The very first effect run fires immediately (no
  // point waiting on initial mount); subsequent runs debounce by 150 ms so
  // sliders / repeated arrow-key presses don't fire a request per tick.
  $effect(() => {
    const snap = $state.snapshot(opts) as ParseOptions;
    if (firstRun) {
      firstRun = false;
      runPreview(snap);
      return;
    }
    const t = setTimeout(() => runPreview(snap), 150);
    return () => clearTimeout(t);
  });

  function confirm() {
    onconfirm($state.snapshot(opts) as ParseOptions);
  }

  // First 10 rows of the preview is enough to verify the parse visually;
  // wasm.previewParse already caps at 20 but we trim again to keep the
  // table compact.
  const visibleRows = $derived(preview ? preview.rows.slice(0, 10) : []);
  const detectedMatches = $derived(
    detection !== null && detection.delimiter === opts.delimiter
  );
</script>

<section class="rounded border border-zinc-200 bg-white">
  <header class="px-4 py-3 border-b border-zinc-200">
    <h2 class="text-sm font-semibold">Configure CSV parsing</h2>
    <p class="text-xs text-zinc-500 mt-0.5">
      File: <span class="font-mono">{file.name}</span>
    </p>
  </header>

  <div class="px-4 py-4 space-y-5">
    <!-- delimiter -->
    <div>
      <div class="flex items-baseline justify-between mb-2">
        <span class="text-xs font-semibold uppercase tracking-wide text-zinc-500">
          Delimiter
        </span>
        {#if detection}
          <span
            class="text-xs"
            class:text-emerald-700={detection.confident}
            class:text-zinc-500={!detection.confident}
          >
            {#if detection.confident}auto-detected:{:else}best guess:{/if}
            <span class="font-mono">{modeLabel(detection.delimiter)}</span>
            {#if !detectedMatches}
              <button
                class="ml-2 underline hover:no-underline"
                onclick={() => {
                  opts.delimiter = detection!.delimiter;
                  mode = byteToMode(detection!.delimiter);
                }}
              >
                use it
              </button>
            {/if}
          </span>
        {/if}
      </div>
      <div class="flex flex-wrap gap-x-5 gap-y-2 text-sm">
        {#each KNOWN_DELIMS as d}
          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="radio"
              name="delim"
              checked={mode === d.mode}
              onchange={() => setMode(d.mode)}
            />
            {d.label} <span class="font-mono text-zinc-400">{d.symbol}</span>
          </label>
        {/each}
        <label class="flex items-center gap-2 cursor-pointer">
          <input
            type="radio"
            name="delim"
            checked={mode === 'custom'}
            onchange={() => setMode('custom')}
          />
          Custom:
          <input
            type="text"
            value={customChar}
            oninput={(e) => setCustomChar((e.currentTarget as HTMLInputElement).value)}
            onfocus={() => (mode = 'custom')}
            maxlength="1"
            class="w-10 px-2 py-0.5 border border-zinc-300 rounded text-center font-mono"
            placeholder="?"
          />
        </label>
      </div>
    </div>

    <!-- skip lines -->
    <div>
      <label for="skip-lines" class="block text-xs font-semibold uppercase tracking-wide text-zinc-500 mb-2">
        Skip first lines
      </label>
      <div class="flex items-center gap-3">
        <input
          id="skip-lines"
          type="number"
          min="0"
          max="100"
          step="1"
          bind:value={opts.skipLines}
          class="w-20 px-2 py-1 border border-zinc-300 rounded text-sm font-mono"
        />
        <span class="text-xs text-zinc-500">
          drop this many raw lines before the header row (for files with a metadata preamble)
        </span>
      </div>
    </div>

    <!-- preview -->
    <div>
      <div class="flex items-baseline justify-between mb-2">
        <span class="text-xs font-semibold uppercase tracking-wide text-zinc-500">
          Preview
        </span>
        {#if loading}
          <span class="text-xs text-zinc-400">loading…</span>
        {/if}
      </div>
      {#if errorMsg}
        <div class="rounded border border-red-300 bg-red-50 px-3 py-2 text-xs text-red-800 font-mono">
          {errorMsg}
        </div>
      {:else if preview && preview.headers.length > 0}
        <div class="overflow-x-auto rounded border border-zinc-200">
          <table class="text-xs w-full">
            <thead class="bg-zinc-50 text-zinc-600">
              <tr>
                {#each preview.headers as h}
                  <th class="px-3 py-1.5 text-left font-mono font-semibold border-r border-zinc-200 last:border-r-0">
                    {h}
                  </th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each visibleRows as row}
                <tr class="border-t border-zinc-100">
                  {#each row as cell}
                    <td class="px-3 py-1 font-mono text-zinc-700 border-r border-zinc-100 last:border-r-0 whitespace-nowrap">
                      {cell}
                    </td>
                  {/each}
                </tr>
              {/each}
              {#if visibleRows.length === 0}
                <tr>
                  <td class="px-3 py-3 text-zinc-500 text-center" colspan={preview.headers.length}>
                    No rows parsed — try a different delimiter or fewer skipped lines.
                  </td>
                </tr>
              {/if}
            </tbody>
          </table>
        </div>
      {:else if preview}
        <div class="rounded border border-zinc-200 px-3 py-3 text-xs text-zinc-500 text-center">
          No header detected — try a different delimiter or fewer skipped lines.
        </div>
      {/if}
    </div>
  </div>

  <footer class="px-4 py-3 border-t border-zinc-200 flex justify-between items-center bg-zinc-50">
    <button
      class="px-3 py-1 text-sm border border-zinc-300 rounded hover:bg-zinc-100 bg-white"
      onclick={oncancel}
    >
      Cancel
    </button>
    <button
      class="px-6 py-2 bg-zinc-900 text-white rounded font-medium hover:bg-zinc-700 disabled:opacity-50"
      onclick={confirm}
      disabled={!preview || preview.headers.length === 0}
    >
      Use these settings →
    </button>
  </footer>
</section>
