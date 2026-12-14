<script lang="ts">
  import type { Snippet } from 'svelte'
  import { scrim, sheet } from '../lib/motion'
  import { swipeDown } from '../lib/swipe'

  let { title, tall = false, onclose, children }: { title: string; tall?: boolean; onclose: () => void; children: Snippet } = $props()

  let dialog: HTMLDialogElement
  let panel: HTMLDivElement
  let drag = $state(0)

  // Without this the first field takes focus, and the keyboard covers the sheet.
  $effect(() => {
    panel.autofocus = true
    dialog.showModal()
  })

  // Anywhere counts, including the dimmed space around the sheet.
  const swipe = swipeDown({ move: (d) => (drag = d), dismiss: () => onclose(), threshold: 90 })
</script>

<!-- Whoever opened the sheet removes it, and the transitions play on the way out. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialog}
  {@attach swipe}
  aria-label={title}
  oncancel={(e) => { e.preventDefault(); onclose() }}
>
  <div class="scrim" role="presentation" transition:scrim|global onclick={onclose}></div>
  <div bind:this={panel} tabindex="-1" class="panel" class:tall class:dragging={drag > 0} style:--drag="{drag}px" transition:sheet|global={() => drag}>
    <div class="grab" data-handle><i></i></div>
    {@render children()}
  </div>
</dialog>

<style>
  dialog {
    position: fixed; inset: 0; width: 100%; height: 100%; max-width: none; max-height: none;
    margin: 0; padding: 0; border: 0; background: none; color: inherit;
    /* Not `hidden`: focusing the panel as it rises would scroll the dialog, making it jump up and settle back. */
    overflow: clip;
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
