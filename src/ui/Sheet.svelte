<script lang="ts">
  import type { Snippet } from 'svelte'

  let { title, tall = false, onclose, children }: { title: string; tall?: boolean; onclose: () => void; children: Snippet } = $props()

  let dialog: HTMLDialogElement
  let panel: HTMLDivElement
  let drag = $state(0)
  let from: number | null = null
  let leaving = $state(false)

  // Without this the first field takes focus, and the keyboard covers the sheet.
  $effect(() => {
    panel.autofocus = true
    dialog.showModal()
  })

  function leave() {
    if (leaving) return
    leaving = true
    setTimeout(onclose, 220)
  }
  function down(e: PointerEvent) {
    from = e.clientY
    ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
  }
  function move(e: PointerEvent) {
    if (from !== null) drag = Math.max(0, e.clientY - from)
  }
  function up() {
    from = null
    if (drag > 90) leave()
    else drag = 0
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialog}
  class:leaving
  aria-label={title}
  oncancel={(e) => { e.preventDefault(); leave() }}
  onclick={(e) => e.target === dialog && leave()}
>
  <div bind:this={panel} tabindex="-1" class="panel" class:tall class:dragging={drag > 0} style:--drag="{drag}px">
    <div class="grab" role="presentation" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}><i></i></div>
    {@render children()}
  </div>
</dialog>

<style>
  dialog {
    position: fixed; inset: 0; width: 100%; height: 100%; max-width: none; max-height: none;
    margin: 0; padding: 0; border: 0; background: none; color: inherit; overflow: hidden;
  }
  dialog::backdrop { background: rgb(0 0 0 / 0.6); animation: fade 0.25s ease; transition: opacity 0.22s; }
  .leaving::backdrop { opacity: 0; }
  .panel {
    position: absolute; bottom: 0; left: 0; right: 0; max-width: 560px; margin: 0 auto;
    max-height: calc(100% - var(--top) - 24px);
    display: flex; flex-direction: column; outline: 0;
    background: var(--raised); border-radius: 24px 24px 0 0;
    padding: 0 var(--side) var(--bottom);
    transform: translateY(var(--drag)); transition: transform 0.22s cubic-bezier(0.3, 0.7, 0.3, 1);
    animation: rise 0.32s cubic-bezier(0.2, 0.9, 0.3, 1);
  }
  .tall { height: calc(100% - var(--top) - 24px); }
  .dragging { transition: none; }
  .leaving .panel { transform: translateY(100%); }
  .grab { padding: 10px 0 16px; touch-action: none; flex: none; }
  i { display: block; width: 36px; height: 4px; margin: 0 auto; border-radius: 2px; background: #555; }
  @keyframes rise { from { transform: translateY(100%); } }
  @keyframes fade { from { opacity: 0; } }
</style>
