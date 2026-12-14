<script lang="ts">
  import { device } from '../lib/api'
  import { clock } from '../lib/format'
  import type { Item } from '../lib/item.svelte'

  let { item, playing = $bindable(false) }: { item: Item; playing?: boolean } = $props()

  const MIN = 1
  let audio = $state<HTMLAudioElement>()
  let wave = $state<HTMLDivElement>()
  let time = $state(0)
  let dragging = $state<'start' | 'end' | 'seek' | null>(null)

  const total = $derived(item.audio?.duration ?? 1)
  /** Few enough bars to read as a shape at phone width. */
  const bars = $derived.by(() => {
    const peaks = item.audio?.peaks ?? []
    const count = Math.min(64, peaks.length)
    return Array.from({ length: count }, (_, i) =>
      Math.max(...peaks.slice(Math.floor((i * peaks.length) / count), Math.ceil(((i + 1) * peaks.length) / count))))
  })
  const pct = (t: number) => `${(t / total) * 100}%`

  $effect(() => {
    if (!playing) return
    let frame = requestAnimationFrame(function tick() {
      if (audio && !dragging) {
        time = audio.currentTime
        if (time >= item.end - 0.02) {
          audio.pause()
          seek(item.start)
        }
      }
      frame = requestAnimationFrame(tick)
    })
    return () => cancelAnimationFrame(frame)
  })

  function seek(t: number) {
    time = Math.min(Math.max(t, item.start), item.end)
    if (audio) audio.currentTime = time
  }

  export async function toggle() {
    if (!audio) return
    if (!audio.paused) return audio.pause()
    if (time < item.start || time >= item.end - 0.05) seek(item.start)
    await audio.play().catch(() => {})
  }

  function set(which: 'start' | 'end' | 'seek', t: number) {
    if (which === 'start') item.start = Math.min(Math.max(0, t), Math.max(0, item.end - MIN))
    else if (which === 'end') item.end = Math.max(Math.min(total, t), Math.min(total, item.start + MIN))
    else return seek(t)
    item.touch()
    time = Math.min(Math.max(time, item.start), item.end)
  }

  const at = (e: PointerEvent) => {
    const box = wave!.getBoundingClientRect()
    return Math.min(Math.max((e.clientX - box.left) / box.width, 0), 1) * total
  }

  function down(e: PointerEvent, which: 'start' | 'end' | 'seek') {
    e.stopPropagation()
    dragging = which
    ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
    if (which === 'seek') seek(at(e))
    else device.haptic('select')
  }
  function move(e: PointerEvent) {
    if (dragging) set(dragging, at(e))
  }
  function up() {
    // Landing on the new start lets the next tap on play audition the trim.
    if (dragging === 'start') seek(item.start)
    else if (dragging === 'end') seek(time)
    dragging = null
  }
  function key(e: KeyboardEvent, which: 'start' | 'end') {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -10, PageUp: 10 }[e.key]
    if (!step) return
    e.preventDefault()
    set(which, item[which] + step * 0.5)
  }
  function reset() {
    item.start = 0
    item.end = total
    item.touch()
  }
</script>

{#snippet handle(which: 'start' | 'end', label: string)}
  <div
    class="handle {which}"
    role="slider"
    tabindex="0"
    aria-label={label}
    aria-valuemin={0}
    aria-valuemax={Math.round(total)}
    aria-valuenow={Math.round(item[which])}
    aria-valuetext={clock(item[which])}
    style:left={pct(item[which])}
    onpointerdown={(e) => down(e, which)}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onkeydown={(e) => key(e, which)}
  ><i></i></div>
{/snippet}

<section aria-label="Preview and trim">
  {#if item.audio}
    <div class="wave" class:trimmed={item.trimmed} bind:this={wave} data-noswipe>
      <div class="bars" role="presentation" onpointerdown={(e) => down(e, 'seek')} onpointermove={move} onpointerup={up} onpointercancel={up}>
        {#each bars as peak, i}
          {@const t = ((i + 0.5) / bars.length) * total}
          <b style:height="{Math.max(6, peak * 100)}%" class:out={t < item.start || t > item.end} class:done={t <= time}></b>
        {/each}
      </div>
      <div class="frame" style:left={pct(item.start)} style:right="{100 - (item.end / total) * 100}%"></div>
      {@render handle('start', 'Trim start')}
      {@render handle('end', 'Trim end')}
    </div>
    <div class="times small dim num">
      <span>{clock(dragging === 'start' ? item.start : time)}</span>
      {#if item.trimmed}
        <button class="reset" onclick={reset}>{clock(item.end - item.start)} selected · Reset</button>
      {:else}
        <span class="hint">Drag the ends to trim</span>
      {/if}
      <span class="right">{clock(dragging === 'end' || item.trimmed ? item.end : total)}</span>
    </div>
    {#if item.previewUrl}
      <audio bind:this={audio} src={item.previewUrl} preload="auto" onplay={() => (playing = true)} onpause={() => (playing = false)} onended={() => seek(item.start)}></audio>
    {/if}
  {:else}
    <div class="wave idle" aria-hidden="true">
      {#each { length: 64 } as _, i}<b class:done={item.phase === 'fetching' && i / 64 < item.progress} style:height="{18 + 34 * Math.abs(Math.sin(i * 0.55) * Math.cos(i * 0.21))}%"></b>{/each}
    </div>
    <p class="small dim wait num">
      {#if item.phase === 'fetching'}{item.progress > 0.99 ? 'Reading audio…' : `Loading ${Math.round(item.progress * 100)}%`}{:else if item.error}The audio didn’t load.{:else}&nbsp;{/if}
    </p>
  {/if}
</section>

<style>
  .wave { position: relative; height: 72px; margin: 0 14px; }
  .bars, .idle { display: flex; align-items: center; gap: 2px; }
  .bars { position: absolute; inset: 10px 3px; touch-action: pan-y; }
  b { flex: 1; min-width: 0; border-radius: 2px; background: rgb(255 255 255 / 0.32); transition: background-color 0.12s; }
  .done { background: #fff; }
  .out { background: rgb(255 255 255 / 0.12); }
  .frame { position: absolute; top: 0; bottom: 0; border: solid rgb(255 255 255 / 0.16); border-width: 2px 0; pointer-events: none; }
  .trimmed .frame { border-color: var(--accent); }
  .handle { position: absolute; top: 0; bottom: 0; width: 44px; touch-action: none; cursor: ew-resize; outline: 0; }
  .handle.start { margin-left: -36px; }
  .handle.end { margin-left: -8px; }
  .handle i { position: absolute; top: 0; bottom: 0; width: 14px; background: #3d3d3d; transition: background-color 0.2s; }
  .start i { right: 8px; border-radius: 8px 0 0 8px; }
  .end i { left: 8px; border-radius: 0 8px 8px 0; }
  .handle i::after { content: ''; position: absolute; inset: 26px 6px; background: #fff; border-radius: 1px; }
  .trimmed .handle i { background: var(--accent); }
  .trimmed .handle i::after { background: #000; }
  .handle:focus-visible i { outline: 2px solid #fff; outline-offset: 2px; }
  .times { display: flex; justify-content: space-between; align-items: center; min-height: 40px; }
  .times > span:not(.hint) { width: 52px; }
  .right { text-align: right; }
  .reset { color: var(--accent); font-weight: 600; padding: 10px 12px; }
  .idle { margin: 0; padding: 10px 0; opacity: 0.6; }
  .wait { text-align: center; min-height: 40px; display: grid; place-items: center; }
</style>
