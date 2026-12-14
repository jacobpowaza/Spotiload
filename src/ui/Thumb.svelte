<script lang="ts">
  import { library, type Row } from '../lib/library.svelte'
  import Icon from './Icon.svelte'

  let { row, size = 24, plain = false }: { row: Row; size?: number; /** Leaves the space empty without a cover. */ plain?: boolean } = $props()
  let url = $state<string | null>(null)

  /** Reads the cover once the row comes near the screen. */
  function near(node: HTMLElement) {
    const wanted = row
    let gone = false
    const watch = new IntersectionObserver((seen) => {
      if (!seen.some((s) => s.isIntersecting)) return
      watch.disconnect()
      void library.cover(wanted).then((found) => gone || (url = found))
    }, { rootMargin: '300px' })
    watch.observe(node)
    return () => {
      gone = true
      watch.disconnect()
    }
  }
</script>

<span {@attach near}>{#if url}<img src={url} alt="" />{:else if !plain}<Icon name="file" {size} />{/if}</span>

<style>
  span { width: 100%; height: 100%; display: grid; place-items: center; }
</style>
