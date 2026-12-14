<script lang="ts">
  import { api, device, errorOf, type Cover } from '../lib/api'
  import type { Item } from '../lib/item.svelte'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'
  import Spinner from './Spinner.svelte'

  let { item, onclose }: { item: Item; onclose: () => void } = $props()

  const TABS = { web: 'Web', albums: 'Albums', google: 'Google' }
  let tab = $state<keyof typeof TABS>('web')
  // svelte-ignore state_referenced_locally
  let query = $state([item.meta.artist, item.meta.title || item.meta.album, 'cover'].filter(Boolean).join(' '))
  let covers = $state.raw<Cover[] | null>(null)
  let message = $state('')
  let busy = $state<string | null>(null)
  /** The next page of web results, or null when there are no more. */
  let next = $state<number | null>(null)
  let loadingMore = $state(false)
  let copied = $state(false)
  let grid = $state<HTMLElement>()
  let turn = 0

  async function search() {
    const mine = ++turn
    const text = query.trim()
    message = ''
    next = null
    if (tab === 'google') return void device.clipboardHasImage().then((has) => (copied = has)).catch(() => {})
    if (!text) return void ((covers = []), (message = 'Type something to search for.'))
    covers = null
    grid?.scrollTo(0, 0)
    try {
      // Album catalogues match names only, so describing the picture finds nothing there.
      const name = text.replace(/(\s+(alternat\w+|alt|album|single))*\s+(cover|art|artwork)(\s+art)?$/i, '')
      const found = await (tab === 'web' ? api.images(text, 0) : api.albums(name))
      if (mine !== turn) return
      covers = found
      if (!found.length) message = `No ${tab === 'web' ? 'images' : 'albums'} found for “${tab === 'web' ? text : name}”.`
      else if (tab === 'web') next = 1
    } catch (e) {
      if (mine !== turn) return
      covers = []
      message = errorOf(e).message
    }
  }
  void search()

  /** Pictures from the web arrive one by one, so each fades in when it has loaded, not before. */
  function fadeIn(img: HTMLImageElement) {
    if (img.complete) return
    img.style.animation = 'none'
    const show = () => (img.style.animation = '')
    img.addEventListener('load', show, { once: true })
    return () => img.removeEventListener('load', show)
  }

  async function more() {
    if (next === null || loadingMore) return
    const mine = turn
    loadingMore = true
    const found = await api.images(query.trim(), next).catch(() => [])
    loadingMore = false
    if (mine !== turn) return
    const known = new Set(covers?.map((c) => c.full))
    const fresh = found.filter((c) => !known.has(c.full))
    covers = [...(covers ?? []), ...fresh]
    next = fresh.length ? next + 1 : null
  }

  async function use(key: string, source: () => Promise<Blob | null>) {
    if (busy) return
    busy = key
    message = ''
    try {
      const image = await source()
      if (image) {
        await item.setArtwork(image)
        device.haptic('tap')
        onclose()
      }
    } catch {
      message = 'That image couldn’t be loaded. Try another.'
    }
    busy = null
  }

  /** Some websites refuse to share the original, so fall back to the search engine's copy. */
  const pick = (c: Cover) => use(c.full, async () => {
    try {
      const image = await api.image(c.full)
      await createImageBitmap(image)
      return image
    } catch {
      return api.image(c.thumb)
    }
  })

  async function google() {
    const search = new URLSearchParams({ q: query.trim(), udm: '2', tbs: 'iar:s' })
    try {
      await device.browse(`https://www.google.com/search?${search}`)
      copied = await device.clipboardHasImage()
    } catch (e) {
      message = errorOf(e).message
    }
  }
</script>

<Sheet title="Cover art" tall {onclose}>
  <form role="search" onsubmit={(e) => { e.preventDefault(); (document.activeElement as HTMLElement)?.blur(); if (tab === 'google') void google(); else void search() }}>
    <label class="field">
      <Icon name="search" size={20} />
      <input type="search" bind:value={query} enterkeyhint="search" autocomplete="off" aria-label="Search for cover art" placeholder="Search for any picture" />
    </label>
    <!-- On iOS this opens the system menu with Photo Library, Camera and Files. No photo permission is needed. -->
    <label class="photo press">
      {#if busy === 'photo'}<Spinner size={18} />{:else}<Icon name="photo" size={20} />{/if} Photos
      <input type="file" accept="image/*" onchange={(e) => { const f = e.currentTarget.files?.[0]; e.currentTarget.value = ''; if (f) void use('photo', async () => f) }} />
    </label>
  </form>
  <div class="tabs" role="tablist">
    {#each Object.entries(TABS) as [id, name] (id)}
      <button role="tab" aria-selected={tab === id} onclick={() => { if (tab !== id) { tab = id as typeof tab; void search() } }}>{name}</button>
    {/each}
  </div>
  {#if message}<p class="message dim" role="status">{message}</p>{/if}

  {#if tab === 'google'}
    <div class="google">
      <ol>
        <li>Open Google Images. Your search is already filled in, with square pictures only.</li>
        <li>Tap a picture, then hold it and choose <b>Copy</b>.</li>
        <li>Close Google and tap <b>Use copied image</b>.</li>
      </ol>
      <button class="pill plain wide press" disabled={!query.trim()} onclick={google}>Open Google Images</button>
      {#if copied}<button class="pill accent wide press" disabled={!!busy} onclick={() => use('copied', async () => {
        const image = await device.clipboardImage()
        if (!image) message = 'There’s no picture on your clipboard.'
        return image
      })}>Use copied image</button>{/if}
    </div>
  {:else}
    <div class="scroll grid" bind:this={grid}>
      {#if covers}
        {#each covers as c (c.full)}
          <button class="press" onclick={() => pick(c)} aria-label="Use {c.title}, {c.subtitle}">
            <span class="art">
              <img src={c.thumb} alt="" loading="lazy" {@attach fadeIn} onerror={(e) => ((e.currentTarget as HTMLElement).closest('button')!.hidden = true)} />
              {#if busy === c.full}<span class="busy"><Spinner size={24} /></span>{/if}
            </span>
            <span class="small clip name">{c.title || 'Untitled'}</span>
            <span class="small clip dim num">{c.subtitle}</span>
          </button>
        {/each}
        {#if next !== null}<button class="pill quiet more press" disabled={loadingMore} onclick={more}>{loadingMore ? 'Loading…' : 'Show more'}</button>{/if}
      {:else}
        {#each { length: 12 } as _}<span class="art blank"></span>{/each}
      {/if}
    </div>
  {/if}
</Sheet>

<style>
  form { display: flex; gap: 8px; flex: none; }
  .field { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; height: 46px; padding: 0 14px; background: var(--control); border-radius: 14px; color: var(--dim); }
  .field input { flex: 1; color: var(--text); }
  .field:focus-within { box-shadow: 0 0 0 2px #fff; }
  .photo { position: relative; display: flex; align-items: center; gap: 8px; height: 46px; padding: 0 16px; background: #fff; color: #000; border-radius: 14px; font-weight: 700; font-size: 15px; }
  .photo input { position: absolute; inset: 0; opacity: 0; width: 100%; font-size: 0; }
  .photo:focus-within { box-shadow: 0 0 0 2px var(--accent); }
  .tabs { flex: none; display: flex; gap: 8px; margin-top: 12px; }
  .tabs button { min-height: 36px; padding: 0 16px; border-radius: 99px; background: var(--control); font-size: 14px; font-weight: 600; transition: background-color 0.2s, color 0.2s; }
  .tabs [aria-selected='true'] { background: var(--accent); color: #000; }
  .message { padding: 20px 0 0; text-align: center; }
  .google { animation: enter 0.3s var(--spring); }
  .grid { animation: enter 0.3s var(--spring); flex: 1; min-height: 0; margin-top: 16px; display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); align-content: start; gap: 18px 14px; }
  .grid button:not(.pill) { text-align: left; min-width: 0; }
  .grid .art { aspect-ratio: 1; border-radius: 10px; }
  .busy { position: absolute; inset: 0; display: grid; place-items: center; background: rgb(0 0 0 / 0.6); color: #fff; }
  .name { margin-top: 8px; font-weight: 600; }
  .more { grid-column: 1 / -1; margin: 4px 0 12px; }
  .blank { animation: pulse 1.2s ease-in-out infinite alternate; }
  ol { margin: 22px 0 24px; padding: 0; list-style: none; counter-reset: step; display: grid; gap: 16px; color: var(--dim); }
  ol li { position: relative; padding-left: 42px; min-height: 28px; counter-increment: step; text-wrap: pretty; }
  ol li::before { content: counter(step); position: absolute; left: 0; top: -2px; width: 28px; height: 28px; border-radius: 50%; display: grid; place-items: center; background: var(--control); color: var(--text); font-weight: 700; font-size: 14px; }
  ol b { color: var(--text); font-weight: 600; }
  @keyframes pulse { to { opacity: 0.5; } }
</style>
