<script lang="ts">
  import { device, errorOf } from '../lib/api'
  import { clock, megabytes } from '../lib/format'
  import { library, type Row } from '../lib/library.svelte'
  import { collapse, reorder } from '../lib/motion'
  import { preview } from '../lib/preview.svelte'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'
  import Spinner from './Spinner.svelte'
  import Thumb from './Thumb.svelte'

  let { opening, onopen, onsay }: {
    /** The row being opened. */
    opening: string | null
    onopen: (row: Row, cover?: boolean) => void
    onsay: (text: string) => void
  } = $props()

  const SORTS = { recent: 'Recent', title: 'Title', artist: 'Artist' }
  let sort = $state<keyof typeof SORTS>('recent')
  let filter = $state('')
  let menu = $state.raw<Row | null>(null)
  let sheet = $state<'delete' | 'clear' | 'folder' | null>(null)
  let busy = $state(false)
  /** Only a deleted row closes up. Searching must not wait for rows to leave. */
  let deleting = $state<string | null>(null)

  const compare = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true }).compare
  function arrange(rows: Row[]) {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean)
    const found = rows.filter((r) => {
      const text = `${r.title} ${r.artist} ${r.album}`.toLowerCase()
      return words.every((w) => text.includes(w))
    })
    if (sort === 'title') found.sort((a, b) => compare(a.title, b.title))
    // Songs without an artist go last.
    if (sort === 'artist') found.sort((a, b) => Number(!a.artist) - Number(!b.artist) || compare(a.artist, b.artist) || compare(a.title, b.title))
    return found
  }
  const main = $derived(arrange(library.inSpotify))
  const rest = $derived(arrange(library.elsewhere))
  const total = $derived(library.inSpotify.length + library.elsewhere.length)
  const songs = (n: number) => (n === 1 ? '1 song' : `${n} songs`)

  function close() {
    menu = null
    sheet = null
  }
  function edit(row: Row, cover = false) {
    close()
    onopen(row, cover)
  }
  async function run(work: () => Promise<unknown>, done = '') {
    if (busy) return
    busy = true
    try {
      const result = await work()
      if (done && result !== false) onsay(done)
    } catch (e) {
      device.haptic('error')
      onsay(errorOf(e).message)
      void library.load()
    }
    busy = false
    close()
  }
  function remove(row: Row) {
    if (preview.row?.id === row.id) preview.stop()
    deleting = row.id
    void run(() => library.remove(row), 'Song deleted')
  }
</script>

{#snippet list(rows: Row[])}
  <ul>
    {#each rows as row (row.id)}
      {@const current = preview.row?.id === row.id}
      <li animate:reorder out:collapse={{ when: deleting === row.id }}>
        <button class="art press" aria-label="{current && preview.playing ? 'Pause' : 'Play'} {row.title}" onclick={() => preview.toggle(row)}>
          <Thumb {row} plain />
          <span class="over" class:current>{#if current && preview.loading}<Spinner size={20} />{:else}<Icon name={current && preview.playing ? 'pause' : 'play'} size={20} />{/if}</span>
        </button>
        <button class="song press" aria-label="Edit {row.title}" onclick={() => edit(row)}>
          <span class="clip name" class:current>{row.title}</span>
          <span class="small dim clip num">{[row.artist || 'Unknown artist', row.duration && clock(row.duration)].filter(Boolean).join(' · ')}</span>
        </button>
        {#if opening === row.id}<span class="icon-button"><Spinner size={20} /></span>
        {:else}<button class="icon-button press dim" aria-label="More for {row.title}" onclick={() => (menu = row)}><Icon name="more" size={20} /></button>{/if}
      </li>
    {/each}
  </ul>
{/snippet}

<main>
  <header>
    <h1>Your Library</h1>
    {#if total > 1}
      <button class="sort small press" aria-label="Sorted by {SORTS[sort]}. Change" onclick={() => { const keys = Object.keys(SORTS) as (typeof sort)[]; sort = keys[(keys.indexOf(sort) + 1) % keys.length]!; device.haptic('select') }}><Icon name="sort" size={16} /> {SORTS[sort]}</button>
    {/if}
  </header>

  {#if !library.loaded}
    <p class="wait"><Spinner size={28} /></p>
  {:else}
    {#if library.problem}<p class="bad small problem" role="alert">{library.problem}</p>{/if}

    {#if !library.folder.linked}
      <section class="connect">
        <span class="badge"><Icon name="folder" size={26} /></span>
        <h2>See your Spotify local files</h2>
        <p class="dim">Connect Spotify’s folder once to play, edit and delete every song in it from here.</p>
        <ol class="small">
          <li>In Spotify, open <b>Settings and privacy</b>, then <b>Apps and devices</b>, and turn on <b>Local audio files</b>.</li>
          <li>Tap Connect, go to <b>On My iPhone</b>, open <b>Spotify</b> and tap <b>Open</b>.</li>
        </ol>
        <button class="pill accent wide press" disabled={busy} onclick={() => run(() => library.link(), 'Spotify folder connected')}>Connect</button>
      </section>
    {/if}

    {#if total > 8}
      <label class="filter"><Icon name="search" size={18} /><input type="search" bind:value={filter} placeholder="Find a song" aria-label="Find a song" autocomplete="off" enterkeyhint="done" /></label>
    {/if}

    {#if library.folder.linked}
      {#if main.length}
        {@render list(main)}
      {:else if !library.inSpotify.length && !library.problem}
        <p class="dim none">There are no songs in the {library.folder.name} folder yet. Songs you save there show up here.</p>
      {/if}
    {/if}
    {#if rest.length}
      <div class="heading">
        <h2>{library.folder.linked ? 'Not in Spotify' : 'Made in Spotiload'}</h2>
        <p class="small dim">{library.folder.linked ? 'Open a song to save it to your folder.' : 'Open a song to change it or save it again.'}</p>
      </div>
      {@render list(rest)}
    {/if}
    {#if filter && !main.length && !rest.length}<p class="dim none">No songs match “{filter}”.</p>{/if}

    {#if library.folder.linked || library.songs.length}
      <footer class="small dim num">
        {#if library.folder.linked}<p>{songs(library.inSpotify.length)} in {library.folder.name} · <button onclick={() => (sheet = 'folder')}>Disconnect</button></p>{/if}
        {#if library.songs.length}<p>{megabytes(library.songs.reduce((n, s) => n + s.bytes, 0))} of originals kept in the app · <button onclick={() => (sheet = 'clear')}>Clear</button></p>{/if}
      </footer>
    {/if}
  {/if}
</main>

{#if sheet === 'delete' && menu}
  {@const row = menu}
  <Sheet title="Delete “{row.title}”?" onclose={close}>
    <h2 class="ask-title">Delete “{row.title}”?</h2>
    <p class="dim ask">{row.file ? `The file is deleted from the ${library.folder.name} folder on your iPhone.` : 'The song is removed from this app. Copies you saved elsewhere stay where they are.'} This can’t be undone.</p>
    <button class="pill danger wide press" disabled={busy} onclick={() => remove(row)}>Delete</button>
    <button class="pill wide press" onclick={close}>Cancel</button>
  </Sheet>
{:else if menu}
  {@const row = menu}
  <Sheet title={row.title} onclose={close}>
    <div class="menu-head">
      <span class="art"><Thumb {row} /></span>
      <span class="text"><b class="clip">{row.title}</b><span class="small dim clip">{[row.artist, row.album].filter(Boolean).join(' · ') || 'Unknown artist'}</span><span class="small dim clip num">{[row.file?.name.split('.').pop()?.toUpperCase(), megabytes(row.bytes)].filter(Boolean).join(' · ')}</span></span>
    </div>
    <button class="action" onclick={() => edit(row)}><Icon name="edit" /> Edit song</button>
    <button class="action" onclick={() => edit(row, true)}><Icon name="photo" /> Change cover art</button>
    <button class="action bad" onclick={() => (sheet = 'delete')}><Icon name="trash" /> Delete</button>
  </Sheet>
{:else if sheet === 'clear'}
  <Sheet title="Clear the originals?" onclose={close}>
    <h2>Clear the originals?</h2>
    <p class="dim ask">Files in Spotify’s folder stay, but trims and format changes on them can no longer be undone.{#if library.elsewhere.length}&nbsp;{songs(library.elsewhere.length)} not in the folder will be removed from your library.{/if}</p>
    <button class="pill danger wide press" disabled={busy} onclick={() => run(() => library.forgetAll(), 'Originals cleared')}>Clear</button>
    <button class="pill wide press" onclick={close}>Cancel</button>
  </Sheet>
{:else if sheet === 'folder'}
  <Sheet title="Disconnect {library.folder.name}?" onclose={close}>
    <h2>Disconnect {library.folder.name}?</h2>
    <p class="dim ask">Nothing is deleted. You can connect it again at any time.</p>
    <button class="pill plain wide press" disabled={busy} onclick={() => { preview.stop(); void run(() => library.unlink()) }}>Disconnect</button>
    <button class="pill wide press" onclick={close}>Cancel</button>
  </Sheet>
{/if}

<style>
  main { max-width: 560px; margin: 0 auto; padding: calc(var(--top) + 18px) var(--side) 32px; }
  header { display: flex; align-items: center; justify-content: space-between; min-height: 44px; margin-bottom: 14px; }
  .sort { display: flex; align-items: center; gap: 6px; min-height: 36px; padding: 0 14px; border-radius: 99px; background: var(--control); font-weight: 600; }
  .wait { display: grid; place-items: center; padding: 80px 0; color: var(--dim); }
  .problem { padding-bottom: 14px; }
  .connect { padding: 22px 20px 20px; border-radius: 20px; background: linear-gradient(160deg, #1b5f39, #17251c 75%); margin-bottom: 20px; }
  .connect .badge { width: 52px; height: 52px; display: grid; place-items: center; border-radius: 14px; background: var(--accent); color: #000; margin-bottom: 16px; }
  .connect p { margin-top: 6px; color: rgb(255 255 255 / 0.75); }
  ol { margin: 16px 0 20px; padding-left: 18px; display: grid; gap: 8px; color: rgb(255 255 255 / 0.75); }
  ol b { color: #fff; font-weight: 600; }
  .filter { display: flex; align-items: center; gap: 10px; height: 42px; padding: 0 14px; margin-bottom: 10px; background: var(--control); border-radius: 12px; color: var(--dim); }
  .filter input { flex: 1; color: var(--text); }
  ul li { display: flex; align-items: center; margin-right: -10px; content-visibility: auto; contain-intrinsic-height: 70px; }
  ul .art { width: 54px; height: 54px; margin: 8px 0; }
  .over { position: absolute; inset: 0; display: grid; place-items: center; background: rgb(0 0 0 / 0.28); color: #fff; }
  .over.current { background: rgb(0 0 0 / 0.6); color: var(--accent); }
  .song { flex: 1; min-width: 0; text-align: left; padding: 14px 4px 14px 14px; }
  .name { font-weight: 600; }
  .name.current { color: var(--accent); }
  .heading { margin: 28px 0 6px; }
  .none { padding: 28px 12px; text-align: center; text-wrap: balance; }
  footer { text-align: center; padding-top: 22px; }
  footer button { color: var(--text); font-weight: 600; padding: 8px 0; }
  .menu-head { display: flex; align-items: center; gap: 14px; padding-bottom: 14px; margin-bottom: 6px; border-bottom: 1px solid var(--line); }
  .menu-head .art { width: 64px; height: 64px; }
  .text { flex: 1; min-width: 0; }
  .action { display: flex; align-items: center; gap: 16px; width: 100%; min-height: 54px; font-weight: 600; }
  .ask-title { overflow-wrap: anywhere; }
  .ask { margin: 8px 0 20px; }
  .danger { background: #e5484d; color: #fff; }
</style>
