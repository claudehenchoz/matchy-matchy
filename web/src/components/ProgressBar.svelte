<script lang="ts">
  interface Props {
    value: number;
    max: number;
  }
  let { value, max }: Props = $props();

  const pct = $derived(max > 0 ? Math.min(100, (value / max) * 100) : 0);
</script>

<div class="w-full h-2 bg-zinc-100 rounded overflow-hidden">
  <div
    class="h-full bg-zinc-900 transition-[width] duration-150"
    style="width: {pct}%"
  ></div>
</div>
