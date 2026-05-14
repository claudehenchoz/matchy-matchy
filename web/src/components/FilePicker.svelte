<script lang="ts">
  // Prefers the File System Access API (`showOpenFilePicker`) when available
  // because it gives us a `FileSystemFileHandle` we could later re-open
  // without re-prompting. Falls back to `<input type="file">` for Safari and
  // other browsers without FSA support — the resulting `File` still supports
  // `.stream()`, which is all we actually need.

  interface Props {
    onpick: (file: File) => void;
  }
  let { onpick }: Props = $props();

  let dragging = $state(false);
  let inputEl: HTMLInputElement;

  async function pickViaFsa() {
    if (!window.showOpenFilePicker) {
      inputEl.click();
      return;
    }
    try {
      const [handle] = await window.showOpenFilePicker({
        multiple: false,
        types: [
          {
            description: 'CSV files',
            accept: { 'text/csv': ['.csv', '.tsv', '.txt'] },
          },
        ],
        excludeAcceptAllOption: false,
      });
      const file = await handle.getFile();
      onpick(file);
    } catch (err) {
      // User cancellation throws AbortError — ignore silently.
      if (!(err instanceof DOMException && err.name === 'AbortError')) {
        console.error(err);
      }
    }
  }

  function onChange(e: Event) {
    const f = (e.target as HTMLInputElement).files?.[0];
    if (f) onpick(f);
  }

  function onDrop(e: DragEvent) {
    e.preventDefault();
    dragging = false;
    const f = e.dataTransfer?.files?.[0];
    if (f) onpick(f);
  }
</script>

<div
  class="rounded border-2 border-dashed bg-white p-12 text-center transition-colors"
  class:border-zinc-300={!dragging}
  class:border-zinc-900={dragging}
  class:bg-zinc-50={dragging}
  ondragover={(e) => {
    e.preventDefault();
    dragging = true;
  }}
  ondragleave={() => (dragging = false)}
  ondrop={onDrop}
  role="region"
  aria-label="CSV file upload area"
>
  <p class="text-sm text-zinc-600 mb-4">
    Drop a CSV here, or pick one. Your file never leaves this browser.
  </p>
  <button
    class="px-6 py-2 bg-zinc-900 text-white rounded font-medium hover:bg-zinc-700"
    onclick={pickViaFsa}
  >
    Choose CSV
  </button>
  <input
    bind:this={inputEl}
    type="file"
    accept=".csv,.tsv,.txt,text/csv"
    class="hidden"
    onchange={onChange}
  />
</div>
