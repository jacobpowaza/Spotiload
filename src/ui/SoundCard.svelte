<script lang="ts">
  import type { Choice } from '../lib/format'
  import { summary } from '../lib/format'
  import FormatSheet from './FormatSheet.svelte'
  import Icon from './Icon.svelte'
  import Toggle from './Toggle.svelte'

  let { format, quality, note, original, normalize, loudness, onpick, onnormalize }: {
    format: Choice
    quality: number | null
    /** What the choice will do, shown under the format. */
    note: string
    /** Describes the source's own format. */
    original: string
    normalize: boolean
    loudness: string
    onpick: (f: Choice, q: number | null) => void
    onnormalize: (on: boolean) => void
  } = $props()

  let open = $state(false)
</script>

<section class="card">
  <button class="row" onclick={() => (open = true)}>
    <span class="text"><span class="line">Format</span><span class="small dim line">{note}</span></span>
    <span class="value">{summary(format, quality)}</span>
    <span class="dim chevron"><Icon name="next" size={16} /></span>
  </button>
  <Toggle label="Normalize volume" hint={loudness} checked={normalize} onchange={onnormalize} />
</section>

{#if open}<FormatSheet {format} {quality} {original} {onpick} onclose={() => (open = false)} />{/if}

<style>
  .row { display: flex; align-items: center; gap: 8px; width: 100%; padding: 12px 14px 12px 16px; text-align: left; transition: background-color 0.15s; }
  .row:active { background: var(--control); }
  .text { flex: 1; min-width: 0; }
  .line { display: block; }
  .value { font-weight: 600; white-space: nowrap; }
  .chevron { display: grid; }
</style>
