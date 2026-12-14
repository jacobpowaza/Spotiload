<script lang="ts">
  import type { Snippet } from 'svelte'
  import { scrim, sheet } from '../lib/motion'

  let { title, tall = false, onclose, children }: { title: string; tall?: boolean; onclose: () => void; children: Snippet } = $props()

  let dialog: HTMLDialogElement
  let panel: HTMLDivElement
  let drag = $state(0)
  let from: number | null = null
  let last = { y: 0, at: 0 }
  /** Pixels per millisecond, downwards. */
  let speed = 0

  // Without this the first field takes focus, and the keyboard covers the sheet.
  $effect(() => {
    panel.autofocus = true
    dialog.showModal()
  })

  function down(e: PointerEvent) {
    from = e.clientY
    last = { y: e.clientY, at: e.timeStamp }
    speed = 0
    ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
  }
  function move(e: PointerEvent) {
    if (from === null) return
    drag = Math.max(0, e.clientY - from)
    if (e.timeStamp > last.at) speed = (e.clientY - last.y) / (e.timeStamp - last.at)
    last = { y: e.clientY, at: e.timeStamp }
  }
  function up(e: PointerEvent) {
    if (from === null) return
    from = null
    // A short flick closes it too, unless the finger rested before lifting.
    if (drag > 90 || (drag > 24 && speed > 0.5 && e.timeStamp - last.at < 80)) onclose()
    else drag = 0
  }
</script>

<!-- Whoever opened the sheet removes it, and the transitions play on the way out. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialog}
  aria-label={title}
  oncancel={(e) => { e.preventDefault(); onclose() }}
>
  <div class="scrim" role="presentation" transition:scrim|global onclick={onclose}></div>
  <div bind:this={panel} tabindex="-1" class="panel" class:tall class:dragging={drag > 0} style:--drag="{drag}px" transition:sheet|global={() => drag}>
    <div class="grab" role="presentation" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}><i></i></div>
    {@render children()}
  </div>
</dialog>

<style>
  dialog {
    position: fixed; inset: 0; width: 100%; height: 100%; max-width: none; max-height: none;
    margin: 0; padding: 0; border: 0; background: none; color: inherit; overflow: hidden;
  }
  dialog::backdrop { background: none; }
  .scrim { position: absolute; inset: 0; background: rgb(0 0 0 / 0.6); }
  .panel {
    position: absolute; bottom: 0; left: 0; right: 0; max-width: 560px; margin: 0 auto;
    max-height: calc(100% - var(--top) - 24px);
    display: flex; flex-direction: column; outline: 0;
    background: var(--raised); border-radius: 24px 24px 0 0;
    padding: 0 var(--side) var(--bottom);
    transform: translateY(var(--drag)); transition: transform 0.32s var(--spring);
  }
  .tall { height: calc(100% - var(--top) - 24px); }
  .dragging { transition: none; }
  .grab { padding: 10px 0 16px; touch-action: none; flex: none; }
  i { display: block; width: 36px; height: 4px; margin: 0 auto; border-radius: 2px; background: #555; }
</style>
