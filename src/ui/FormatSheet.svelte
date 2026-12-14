<script lang="ts">
  import { device } from '../lib/api'
  import { FORMATS, qualities, type Choice } from '../lib/format'
  import { collapse } from '../lib/motion'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'

  let { format, quality, original, onpick, onclose }: { format: Choice; quality: number | null; original: string; onpick: (f: Choice, q: number | null) => void; onclose: () => void } = $props()

  const options = $derived<{ id: Choice; label: string; hint: string }[]>([{ id: 'original', label: 'Keep original', hint: original }, ...FORMATS])
  const levels = $derived(qualities(format))
  const at = $derived(levels.findIndex((l) => l.value === quality))

  function pick(f: Choice, q: number | null) {
    device.haptic('select')
    onpick(f, q)
  }
</script>

<Sheet title="Format" {onclose}>
  <h2>Format</h2>
  <div class="list" role="radiogroup" aria-label="Format">
    {#each options as o (o.id)}
      <button role="radio" aria-checked={format === o.id} aria-label={o.label} onclick={() => pick(o.id, null)}>
        <span><b>{o.label}</b><span class="small dim hint">{o.hint}</span></span>
        <span class="dot">{#if format === o.id}<Icon name="check" size={16} />{/if}</span>
      </button>
    {/each}
  </div>
  {#if levels.length}
    <div transition:collapse>
      <p class="small dim title">Quality{format === 'mp3' || format === 'm4a' ? ' in kbps' : ''}</p>
      <div class="levels" role="radiogroup" aria-label="Quality">
        {#if at >= 0}<i aria-hidden="true" style:width="calc((100% - 8px) / {levels.length})" style:transform="translateX({at * 100}%)"></i>{/if}
        {#each levels as l (l.value)}
          <button role="radio" aria-checked={quality === l.value} onclick={() => pick(format, l.value)}>{l.label}</button>
        {/each}
      </div>
    </div>
  {/if}
  <button class="pill plain wide press done" onclick={onclose}>Done</button>
</Sheet>

<style>
  .list { margin: 10px 0 0; }
  .list button { display: flex; align-items: center; justify-content: space-between; width: 100%; padding: 10px 0; text-align: left; }
  b { display: block; font-weight: 600; }
  .hint { display: block; }
  .dot { width: 26px; height: 26px; flex: none; border-radius: 50%; border: 2px solid #5a5a5a; display: grid; place-items: center; }
  [aria-checked='true'] .dot { background: var(--accent); border-color: var(--accent); color: #000; animation: pop 0.3s var(--spring); }
  @keyframes pop { from { transform: scale(0.6); } }
  .title { margin: 12px 0 8px; }
  .levels { position: relative; display: flex; padding: 4px; border-radius: 12px; background: rgb(0 0 0 / 0.35); }
  .levels button { flex: 1; min-height: 40px; border-radius: 9px; font-size: 15px; font-weight: 600; color: var(--dim); position: relative; transition: color 0.2s; }
  .levels [aria-checked='true'] { color: #fff; }
  .levels i { position: absolute; top: 4px; bottom: 4px; left: 4px; border-radius: 9px; background: #444; transition: transform 0.3s var(--spring), width 0.3s var(--spring); }
  .done { margin-top: 20px; }
</style>
