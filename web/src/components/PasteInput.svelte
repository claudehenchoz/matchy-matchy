<script lang="ts">
  interface Props {
    value: string;
    disabled?: boolean;
  }
  let { value = $bindable(), disabled = false }: Props = $props();

  const lineCount = $derived(
    value.split('\n').filter((s) => s.trim().length > 0).length
  );
</script>

<section class="rounded border border-zinc-200 bg-white">
  <header class="px-4 py-3 border-b border-zinc-200 flex items-center justify-between">
    <h2 class="text-sm font-semibold">Paste values</h2>
    <span class="text-xs text-zinc-500">
      {lineCount.toLocaleString()} value{lineCount === 1 ? '' : 's'}
    </span>
  </header>
  <textarea
    bind:value
    {disabled}
    rows={10}
    placeholder={'One value per line, e.g.\nAlice\nfrançois\nSMITH, John'}
    class="w-full px-4 py-3 font-mono text-sm border-0 focus:ring-0 resize-y"
  ></textarea>
</section>
