<script lang="ts">
  // Per-column controls: select / fuzzy / threshold. Per-column thresholds
  // are deliberate — see the design plan — so the user can require 95% on a
  // SKU column while accepting 70% on a free-text name column.

  export interface ColumnConfig {
    selected: boolean;
    fuzzy: boolean;
    thresholdPct: number;
  }

  interface Props {
    headers: string[];
    configs: ColumnConfig[];
    firstMatchOnly: boolean;
  }
  let {
    headers,
    configs = $bindable(),
    firstMatchOnly = $bindable(),
  }: Props = $props();
</script>

<section class="rounded border border-zinc-200 bg-white">
  <header class="px-4 py-3 border-b border-zinc-200 flex items-center justify-between">
    <h2 class="text-sm font-semibold">Match against columns</h2>
    <label class="text-xs text-zinc-700 flex items-center gap-2 cursor-pointer">
      <input type="checkbox" bind:checked={firstMatchOnly} class="rounded" />
      First match only (stop scanning after first hit per input)
    </label>
  </header>

  <table class="w-full text-sm">
    <thead class="bg-zinc-50 text-xs uppercase text-zinc-500 tracking-wide">
      <tr>
        <th class="px-4 py-2 text-left w-12">Use</th>
        <th class="px-4 py-2 text-left">Column</th>
        <th class="px-4 py-2 text-left w-24">Fuzzy</th>
        <th class="px-4 py-2 text-left">Threshold %</th>
      </tr>
    </thead>
    <tbody>
      {#each headers as header, i}
        <tr class="border-t border-zinc-100" class:opacity-50={!configs[i]?.selected}>
          <td class="px-4 py-2">
            <input type="checkbox" bind:checked={configs[i].selected} />
          </td>
          <td class="px-4 py-2 font-mono">{header}</td>
          <td class="px-4 py-2">
            <input
              type="checkbox"
              bind:checked={configs[i].fuzzy}
              disabled={!configs[i].selected}
            />
          </td>
          <td class="px-4 py-2">
            <div class="flex items-center gap-3">
              <input
                type="range"
                min="50"
                max="100"
                step="1"
                bind:value={configs[i].thresholdPct}
                disabled={!configs[i].selected || !configs[i].fuzzy}
                class="flex-1"
              />
              <span class="text-xs font-mono w-10 text-right text-zinc-700">
                {configs[i].thresholdPct}%
              </span>
            </div>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</section>
