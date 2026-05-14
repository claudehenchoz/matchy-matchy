<script lang="ts">
  import { downloadCsv } from '../lib/csvExport';
  import type { MatchRow } from '../lib/protocol';
  import type { ColumnConfig } from './ColumnPicker.svelte';

  interface Props {
    results: MatchRow[];
    headers: string[];
    columnConfigs: ColumnConfig[];
    fileName?: string | null;
  }
  let { results, headers, columnConfigs, fileName = null }: Props = $props();

  function download() {
    const fuzzy = columnConfigs.some((c) => c.selected && c.fuzzy);
    const base = (fileName ?? 'matchy-matchy').replace(/\.[^/.]+$/, '');
    downloadCsv(results, {
      headers,
      fuzzy,
      filename: `${base}-matched.csv`,
    });
  }
</script>

<button
  class="px-3 py-1 text-sm border border-zinc-300 rounded hover:bg-zinc-100"
  onclick={download}
>
  Download CSV
</button>
