<script lang="ts">
  // Results table. Renders one row per (input × hit), or a single empty row
  // when an input had no hits. Shows the match-% column only when fuzzy is
  // enabled on at least one selected column.
  //
  // We cap rendering at MAX_ROWS to keep the DOM responsive for huge result
  // sets; the user can still export the full set via the CSV download.

  import type { MatchRow } from '../lib/protocol';
  import type { ColumnConfig } from './ColumnPicker.svelte';

  interface Props {
    results: MatchRow[];
    headers: string[];
    columnConfigs: ColumnConfig[];
  }
  let { results, headers, columnConfigs }: Props = $props();

  const MAX_ROWS = 5000;

  const showScore = $derived(columnConfigs.some((c) => c.selected && c.fuzzy));

  type Display = {
    input: string;
    cells: string[]; // length === headers.length, or empty for no-match
    scorePct: number | null;
  };

  const display = $derived.by(() => {
    const out: Display[] = [];
    for (const r of results) {
      if (r.hits.length === 0) {
        out.push({ input: r.input, cells: [], scorePct: null });
      } else {
        for (const h of r.hits) {
          out.push({ input: r.input, cells: h.row, scorePct: h.scorePct });
        }
      }
      if (out.length >= MAX_ROWS) break;
    }
    return out;
  });

  const totalRowCount = $derived.by(() => {
    let n = 0;
    for (const r of results) n += Math.max(1, r.hits.length);
    return n;
  });
</script>

<section class="rounded border border-zinc-200 bg-white overflow-hidden">
  <div class="overflow-x-auto max-h-[60vh]">
    <table class="w-full text-sm">
      <thead class="bg-zinc-50 text-xs uppercase text-zinc-500 sticky top-0">
        <tr>
          <th class="px-3 py-2 text-left font-semibold border-r border-zinc-200">
            Input
          </th>
          {#each headers as header}
            <th class="px-3 py-2 text-left font-semibold">{header}</th>
          {/each}
          {#if showScore}
            <th class="px-3 py-2 text-right font-semibold">Match %</th>
          {/if}
        </tr>
      </thead>
      <tbody>
        {#each display as row, i}
          <tr
            class="border-t border-zinc-100"
            class:bg-zinc-50={i % 2 === 1}
            class:opacity-60={row.cells.length === 0}
          >
            <td class="px-3 py-1.5 font-mono border-r border-zinc-200">
              {row.input}
            </td>
            {#if row.cells.length === 0}
              {#each headers as _}
                <td class="px-3 py-1.5 text-zinc-400 italic">—</td>
              {/each}
            {:else}
              {#each row.cells as cell}
                <td class="px-3 py-1.5">{cell}</td>
              {/each}
            {/if}
            {#if showScore}
              <td class="px-3 py-1.5 text-right font-mono">
                {row.scorePct === null ? '' : row.scorePct + '%'}
              </td>
            {/if}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if totalRowCount > MAX_ROWS}
    <div class="px-4 py-2 text-xs text-zinc-500 bg-amber-50 border-t border-amber-200">
      Showing first {MAX_ROWS.toLocaleString()} of {totalRowCount.toLocaleString()} rows.
      Use “Download CSV” for the full set.
    </div>
  {/if}
</section>
