<script lang="ts">
  // Rounded dropdown. Scrolling does not change its value.
  let {
    options, value, onchange, width = "",
  }: { options: [string, string][]; value: string; onchange: (v: string) => void; width?: string } = $props();
</script>

<label class="field" style:width={width || null}>
  <select {value} onchange={(e) => onchange((e.currentTarget as HTMLSelectElement).value)}>
    {#each options as [v, label] (v)}<option value={v}>{label}</option>{/each}
  </select>
  <span class="caret">▼</span>
</label>

<style>
  select {
    flex: 1; min-width: 0; background: none; border: 0; outline: 0; color: var(--TEXT); font: 12px var(--font);
    appearance: none; cursor: pointer; height: 100%;
  }
  option { background: var(--PANEL); color: var(--TEXT); }
  .caret { color: var(--TEXT); font-size: 10px; pointer-events: none; }
</style>
