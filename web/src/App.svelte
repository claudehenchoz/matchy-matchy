<script lang="ts">
  // Top-level orchestrator. Holds the worker client and the state machine:
  //   idle → parsing → ready → matching → results
  //
  // Single source of state per concern — file/parse, column config, paste,
  // results — so each child component can `bind:` what it needs.

  import { onDestroy } from 'svelte';
  import FilePicker from './components/FilePicker.svelte';
  import ColumnPicker from './components/ColumnPicker.svelte';
  import type { ColumnConfig } from './components/ColumnPicker.svelte';
  import PasteInput from './components/PasteInput.svelte';
  import ResultsTable from './components/ResultsTable.svelte';
  import ProgressBar from './components/ProgressBar.svelte';
  import ExportButton from './components/ExportButton.svelte';
  import { WorkerClient } from './lib/workerClient';
  import type { ColumnSpec, MatchRow } from './lib/protocol';

  type Phase = 'idle' | 'parsing' | 'ready' | 'matching' | 'results';

  let phase = $state<Phase>('idle');
  let fileName = $state<string | null>(null);
  let headers = $state<string[]>([]);
  let rowCount = $state(0);
  let cacheHit = $state(false);
  let parseProgress = $state<{ bytesRead: number; totalBytes: number } | null>(null);
  let results = $state<MatchRow[] | null>(null);
  let pasteText = $state('');
  let firstMatchOnly = $state(true);
  let columnConfigs = $state<ColumnConfig[]>([]);
  let error = $state<string | null>(null);

  const client = new WorkerClient();
  onDestroy(() => client.terminate());

  async function handleFile(file: File) {
    error = null;
    phase = 'parsing';
    fileName = file.name;
    parseProgress = { bytesRead: 0, totalBytes: file.size };
    try {
      const res = await client.open(file, true, (p) => {
        parseProgress = { bytesRead: p.bytesRead, totalBytes: p.totalBytes };
      });
      headers = res.headers;
      rowCount = res.rowCount;
      cacheHit = res.cacheHit;
      columnConfigs = headers.map(() => ({
        selected: false,
        fuzzy: false,
        thresholdPct: 85,
      }));
      // Sensible default: pre-select the first column for impatient users.
      if (columnConfigs.length > 0) columnConfigs[0].selected = true;
      phase = 'ready';
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      phase = 'idle';
    }
  }

  async function runMatch() {
    const columns: ColumnSpec[] = columnConfigs
      .map((c, i) => ({ ...c, idx: i }))
      .filter((c) => c.selected)
      .map((c) => ({
        column: c.idx,
        fuzzy: c.fuzzy,
        thresholdPct: c.thresholdPct,
      }));
    if (columns.length === 0) {
      error = 'Select at least one column to match against.';
      return;
    }
    const inputs = pasteText
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean);
    if (inputs.length === 0) {
      error = 'Paste some values to match.';
      return;
    }
    error = null;
    phase = 'matching';
    try {
      const rows = await client.match(inputs, { columns, firstMatchOnly });
      results = rows;
      phase = 'results';
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      phase = 'ready';
    }
  }

  function newMatch() {
    results = null;
    phase = 'ready';
  }

  async function newFile() {
    await client.clear();
    results = null;
    headers = [];
    rowCount = 0;
    fileName = null;
    columnConfigs = [];
    pasteText = '';
    phase = 'idle';
  }

  const matchedCount = $derived(
    results ? results.filter((r) => r.hits.length > 0).length : 0
  );
</script>

<main class="max-w-6xl mx-auto px-4 py-8">
  <header class="mb-8 flex items-baseline justify-between">
    <div>
      <h1 class="text-3xl font-bold text-zinc-900">matchy-matchy</h1>
      <p class="text-sm text-zinc-600 mt-1">
        Fuzzy-match pasted values against a CSV column.
        Everything stays in this browser — nothing is uploaded.
      </p>
    </div>
  </header>

  {#if error}
    <div class="mb-4 rounded border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-800">
      {error}
    </div>
  {/if}

  {#if phase === 'idle'}
    <FilePicker onpick={handleFile} />
  {:else if phase === 'parsing'}
    <div class="rounded border border-zinc-200 bg-white p-6">
      <p class="text-sm text-zinc-700 mb-3">
        Parsing <strong>{fileName}</strong>…
      </p>
      {#if parseProgress}
        <ProgressBar value={parseProgress.bytesRead} max={parseProgress.totalBytes} />
        <p class="text-xs text-zinc-500 mt-2 font-mono">
          {(parseProgress.bytesRead / 1024 / 1024).toFixed(1)} MB /
          {(parseProgress.totalBytes / 1024 / 1024).toFixed(1)} MB
        </p>
      {/if}
    </div>
  {:else if phase === 'ready' || phase === 'matching'}
    <div class="space-y-6">
      <div class="rounded border border-zinc-200 bg-white px-4 py-3 text-sm flex justify-between items-center">
        <span class="text-zinc-700">
          <strong>{fileName}</strong>
          <span class="text-zinc-400">·</span>
          {rowCount.toLocaleString()} rows × {headers.length} columns
          {#if cacheHit}<span class="text-emerald-600 ml-2 text-xs">⚡ from cache</span>{/if}
        </span>
        <button
          class="text-xs text-zinc-500 hover:underline"
          onclick={newFile}
        >
          Choose another file
        </button>
      </div>

      <ColumnPicker {headers} bind:configs={columnConfigs} bind:firstMatchOnly />
      <PasteInput bind:value={pasteText} disabled={phase === 'matching'} />

      <button
        class="px-6 py-2 bg-zinc-900 text-white rounded font-medium hover:bg-zinc-700 disabled:opacity-50"
        onclick={runMatch}
        disabled={phase === 'matching'}
      >
        {phase === 'matching' ? 'Matching…' : 'Match'}
      </button>
    </div>
  {:else if phase === 'results' && results}
    <div class="space-y-4">
      <div class="flex flex-wrap gap-2 justify-between items-center">
        <p class="text-sm text-zinc-700">
          <strong>{matchedCount.toLocaleString()}</strong>
          of <strong>{results.length.toLocaleString()}</strong> inputs matched.
        </p>
        <div class="flex gap-2">
          <ExportButton {results} {headers} {columnConfigs} {fileName} />
          <button
            class="px-3 py-1 text-sm border border-zinc-300 rounded hover:bg-zinc-100"
            onclick={newMatch}
          >
            New match
          </button>
        </div>
      </div>
      <ResultsTable {results} {headers} {columnConfigs} />
    </div>
  {/if}

  <footer class="mt-16 pt-6 border-t border-zinc-200 text-xs text-zinc-500">
    Powered by Rust → WASM with rayon threads via SharedArrayBuffer.
  </footer>
</main>
