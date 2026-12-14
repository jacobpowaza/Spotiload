<script lang="ts">
  import { api, device, errorOf, type Link } from './lib/api'
  import { Item } from './lib/item.svelte'
  import { library, type Row } from './lib/library.svelte'
  import { collapse, reorder, rise, still } from './lib/motion'
  import { preview } from './lib/preview.svelte'
  import { Queue } from './lib/queue.svelte'
  import Editor from './ui/Editor.svelte'
  import Icon from './ui/Icon.svelte'
  import LibraryView from './ui/LibraryView.svelte'
  import QueueView from './ui/QueueView.svelte'
  import Spinner from './ui/Spinner.svelte'
  import Thumb from './ui/Thumb.svelte'

  let tab = $state<'add' | 'library'>('add')
  let scrolled = $state({ add: false, library: false })
  let screens: Record<'add' | 'library', HTMLElement | undefined> = { add: undefined, library: undefined }
  let url = $state('')
  let link = $state.raw<Link | null>(null)
  let message = $state('')
  let opening = $state(false)
  let item = $state.raw<Item | null>(null)
  let queue = $state.raw<Queue | null>(null)
  let notice = $state('')
  let clipboard = $state(false)
  let reopening = $state<string | null>(null)
  /** Opens the next editor with its cover search showing. */
  let cover = $state(false)
  let toast = $state('')
  let toasting: ReturnType<typeof setTimeout> | undefined
  let box: HTMLInputElement
  let typing: ReturnType<typeof setTimeout> | undefined
  let turn = 0

  /** Tapping the tab you're on goes back to the top, as iOS apps do. */
  function go(next: typeof tab) {
    if (tab === next) screens[next]?.scrollTo({ top: 0, behavior: still() ? 'auto' : 'smooth' })
    tab = next
  }

  async function checkClipboard() {
    if (!item && !queue) clipboard = await device.clipboardHasLink().catch(() => false)
  }
  $effect(() => {
    // Files may have changed while the app was in the background.
    const back = () => {
      if (document.visibilityState !== 'visible') return
      void library.load()
      void checkClipboard()
    }
    back()
    document.addEventListener('visibilitychange', back)
    return () => document.removeEventListener('visibilitychange', back)
  })
  $effect(() => {
    if (preview.error) say(preview.error)
  })

  function say(text: string) {
    clearTimeout(toasting)
    toast = text
    toasting = setTimeout(() => (toast = ''), 3000)
  }

  function typed() {
    clearTimeout(typing)
    link = null
    message = ''
    const value = url.trim()
    if (!value) return
    typing = setTimeout(async () => {
      try {
        const found = await api.identify(value)
        if (value === url.trim()) link = found
      } catch (e) {
        // While someone is still typing, only complain about links that are clearly the wrong kind.
        if (value === url.trim() && /^https?:\/\/\S+\.\S+\//.test(value)) message = errorOf(e).message
      }
    }, 200)
  }

  /** One song opens in the editor. Several, or a set or playlist, open as a queue. */
  async function open(value: string) {
    const mine = ++turn
    const text = value.trim()
    clearTimeout(typing)
    box?.blur()
    message = ''
    if (!text) return
    url = text.split(/\s+/).length > 1 ? '' : text
    opening = true
    try {
      const found = await api.expand(text)
      if (mine !== turn) return
      const [first, ...rest] = found.links
      const problem = found.problems[0]
      if (!first) {
        message = problem?.error.message ?? 'That doesn’t look like a link.'
        device.haptic('error')
      } else if (!rest.length && !problem) {
        link = first
        const opened = await api.openLink(first.url)
        if (mine !== turn) return void api.close(opened.id)
        show(new Item(opened))
      } else {
        notice = [
          found.dropped && `Only the first ${found.links.length} songs were added.`,
          problem && `${found.problems.length === 1 ? '1 link was' : `${found.problems.length} links were`} skipped: ${problem.error.message}`,
        ].filter(Boolean).join(' ')
        enqueue(new Queue(found.links))
      }
    } catch (e) {
      if (mine !== turn) return
      message = errorOf(e).message
      device.haptic('error')
    } finally {
      if (mine === turn) opening = false
    }
  }

  async function openFiles(files: File[]) {
    const [file, ...rest] = files
    if (!file) return
    if (rest.length) {
      notice = ''
      return enqueue(new Queue(files))
    }
    opening = true
    message = ''
    try {
      const [opened, audio] = await api.openFile(file)
      const next = new Item(opened, audio)
      next.nameFrom(file.name)
      show(next)
    } catch (e) {
      message = errorOf(e).message
    }
    opening = false
  }

  function enqueue(next: Queue) {
    preview.stop()
    queue = next
    url = ''
    link = null
    clipboard = false
  }

  function closeQueue() {
    queue?.close()
    queue = null
  }

  function show(next: Item) {
    preview.stop()
    item?.close()
    item = next
    cover = false
    url = ''
    link = null
    clipboard = false
  }

  function close(result?: 'updated') {
    item?.close()
    item = null
    if (result) say('Song updated')
  }

  async function paste() {
    try {
      const text = await device.clipboardRead()
      if (text) await open(text)
      else box.focus()
    } catch {
      box.focus()
    }
  }

  function pasted(e: ClipboardEvent) {
    const text = e.clipboardData?.getData('text').trim()
    if (text && (/^\S+\.\S+$/.test(text) || /https?:\/\//.test(text))) {
      e.preventDefault()
      void open(text)
    }
  }

  async function openRow(row: Row, withCover = false) {
    if (reopening) return
    reopening = row.id
    preview.stop()
    try {
      if (row.song) show(Item.reopen(await api.reopen(row.song.key), row.file))
      else show(new Item(...(await api.openFrom(row.file!.name)), row.file))
      cover = withCover
    } catch (e) {
      say(errorOf(e).message)
      device.haptic('error')
      void library.load()
    }
    reopening = null
  }
</script>

{#snippet bar(title: string, on: boolean)}
  <div class="bar" class:on aria-hidden="true"><p>{title}</p></div>
{/snippet}

<div class="app" class:behind={!!item || !!queue} inert={!!item || !!queue}>
<div class="scroll home" hidden={tab !== 'add'} bind:this={screens.add} onscroll={(e) => (scrolled.add = e.currentTarget.scrollTop > 56)}>
  {@render bar('Add music', scrolled.add)}
  <main>
    <p class="brand"><svg width="26" height="26" viewBox="130 130 764 764" aria-hidden="true"><circle cx="512" cy="512" r="382" fill="var(--accent)" /><path d="M512 363V581M416 505l96 96 96-96" fill="none" stroke="#000" stroke-width="78" stroke-linecap="round" stroke-linejoin="round" /><path d="M361 610v37q0 29 29 29h244q29 0 29-29v-37" fill="none" stroke="#000" stroke-width="51" stroke-linecap="round" stroke-linejoin="round" /></svg> Spotiload</p>
    <h1>Add music</h1>

    <form onsubmit={(e) => { e.preventDefault(); void open(url) }}>
      <label class="field">
        {#if link}<span class="ok"><Icon name="check" size={20} /></span>{:else}<Icon name="link" size={20} />{/if}
        <input
          bind:this={box} bind:value={url} oninput={typed} onpaste={pasted}
          type="url" inputmode="url" enterkeyhint="go" autocomplete="off" autocapitalize="off" spellcheck="false"
          placeholder="Paste one link or many" aria-label="Link to a song" aria-describedby="status"
        />
        {#if opening}<span class="round"><Spinner /></span>
        {:else if url}<button class="round press" aria-label="Open link"><Icon name="go" size={22} /></button>
        {:else}<button type="button" class="round press" aria-label="Paste" onclick={paste}><Icon name="paste" size={22} /></button>{/if}
      </label>
      <p id="status" class="small" class:bad={message} class:dim={!message} role="status">
        {#if message}{message}
        {:else if opening}Looking up your link…
        {:else if link}{link.label}{link.has_audio ? '' : ': fills in the details, you add the audio file'}
        {:else}SoundCloud, Audius, Archive.org or a file link{/if}
      </p>
    </form>

    {#if clipboard && !opening}
      <button class="tile lead press" onclick={paste} transition:collapse>
        <span class="badge"><Icon name="paste" size={22} /></span>
        <span class="text"><b>Use copied link</b><span class="small line">There’s a link on your clipboard</span></span>
      </button>
    {/if}

    <div class="tiles">
      <label class="tile press">
        <span class="badge"><Icon name="edit" size={22} /></span>
        <span class="text"><b>Edit audio files</b><span class="small dim line">Change details, cover or format</span></span>
        <input type="file" multiple accept="audio/*,.mp3,.m4a,.flac,.wav,.ogg,.aiff" onchange={(e) => { const f = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ''; void openFiles(f) }} />
      </label>
      {#if library.loaded && !library.folder.linked}
        <button class="tile press" onclick={() => (tab = 'library')}>
          <span class="badge"><Icon name="folder" size={22} /></span>
          <span class="text"><b>Connect Spotify</b><span class="small dim line">See and edit your local files</span></span>
        </button>
      {/if}
    </div>

    {#if library.recent.length}
      <div class="heading"><h2>Recently made</h2><button class="small all" onclick={() => (tab = 'library')}>See all</button></div>
      <ul class="grid">
        {#each library.recent as row (row.id)}
          <li animate:reorder>
            <button class="song press" disabled={opening} onclick={() => openRow(row)} aria-label="Edit {row.title}">
              <span class="art"><Thumb {row} size={44} />{#if reopening === row.id}<span class="over"><Spinner size={28} /></span>{/if}</span>
              <span class="clip name">{row.title}</span>
              <span class="small dim clip">{row.artist || 'Unknown artist'}</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else if library.loaded}
      <div class="empty">
        <span class="stack" aria-hidden="true"><i></i><i></i><i><Icon name="file" size={34} /></i></span>
        <b>Nothing here yet</b>
        <p class="small dim">Songs you make show up here and in Your Library, so you can change them later.</p>
      </div>
    {/if}
  </main>
</div>
<div class="scroll library" hidden={tab !== 'library'} bind:this={screens.library} onscroll={(e) => (scrolled.library = e.currentTarget.scrollTop > 56)}>
  {@render bar('Your Library', scrolled.library)}
  <LibraryView opening={reopening} onopen={openRow} onsay={say} />
</div>

{#if preview.row}
  {@const row = preview.row}
  <section class="now" aria-label="Preview" transition:collapse|global>
    <span class="art">{#key row.id}<Thumb {row} size={18} />{/key}</span>
    <span class="text"><span class="clip name small">{row.title}</span><span class="small dim clip">{row.artist || 'Unknown artist'}</span></span>
    <button class="icon-button press" aria-label={preview.playing ? 'Pause preview' : 'Play preview'} disabled={preview.loading} onclick={() => preview.toggle(row)}>{#if preview.loading}<Spinner size={20} />{:else}<Icon name={preview.playing ? 'pause' : 'play'} size={22} />{/if}</button>
    <button class="icon-button press dim" aria-label="Stop preview" onclick={() => preview.stop()}><Icon name="close" size={20} /></button>
    <i style:transform="scaleX({preview.progress})"></i>
  </section>
{/if}
<nav>
  <button aria-current={tab === 'add' ? 'page' : undefined} onclick={() => go('add')}><Icon name="plus" /> Add music</button>
  <button aria-current={tab === 'library' ? 'page' : undefined} onclick={() => { go('library'); void library.load() }}><Icon name="library" /> Your Library</button>
</nav>
</div>

{#if item}
  {#key item}<Editor {item} {cover} onclose={close} />{/key}
{/if}
{#if queue}
  {#key queue}<QueueView {queue} {notice} onclose={closeQueue} />{/key}
{/if}

{#if toast}<p class="toast" role="status" transition:rise>{toast}</p>{/if}

<style>
  .app { height: 100%; display: flex; flex-direction: column; transition: transform 0.38s var(--spring), opacity 0.38s var(--spring); }
  /* Steps back while a screen is over it. */
  .behind { transform: scale(0.94); opacity: 0.5; }
  .app > .scroll { flex: 1; min-height: 0; animation: enter 0.3s var(--spring); }
  /* A title bar that fades in once the large heading has scrolled away. It takes no space. */
  .bar { position: sticky; top: 0; z-index: 3; height: 0; pointer-events: none; }
  .bar p { height: calc(var(--top) + 44px); padding-top: var(--top); display: grid; place-items: center; font-size: 15px; font-weight: 700; background: rgb(14 14 14 / 0.75); -webkit-backdrop-filter: blur(20px); backdrop-filter: blur(20px); border-bottom: 1px solid var(--line); opacity: 0; transition: opacity 0.22s ease; }
  .bar.on p { opacity: 1; }
  [hidden] { display: none; }
  .library { background: radial-gradient(130% 320px at 15% -80px, #1d4a31, transparent), var(--bg); }
  nav { flex: none; display: flex; padding: 6px 0 calc(var(--bottom) - 8px); background: #0a0a0a; border-top: 1px solid var(--line); }
  nav button { flex: 1; display: grid; justify-items: center; gap: 3px; padding: 5px 0; font-size: 11px; font-weight: 600; color: #9a9a9a; transition: color 0.2s; }
  nav [aria-current] { color: #fff; }
  .now { position: relative; flex: none; display: flex; align-items: center; gap: 12px; margin: 0 8px 8px; padding: 8px 4px 8px 8px; border-radius: 12px; background: #1f3d2c; overflow: hidden; }
  .now .art { width: 42px; height: 42px; }
  .now .icon-button + .icon-button { margin-left: -10px; }
  .now i { position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: #fff; transform-origin: left; }
  .toast { position: fixed; left: 50%; bottom: calc(var(--bottom) + 72px); translate: -50% 0; width: max-content; max-width: calc(100% - 40px); padding: 12px 18px; border-radius: 12px; background: #fff; color: #000; font-size: 14px; font-weight: 600; box-shadow: 0 8px 30px rgb(0 0 0 / 0.5); z-index: 5; }
  .home { background: radial-gradient(130% 420px at 15% -80px, #1f7444, transparent), var(--bg); }
  main { max-width: 520px; margin: 0 auto; padding: calc(var(--top) + 18px) var(--side) 32px; }
  .brand { display: flex; align-items: center; gap: 9px; font-weight: 700; letter-spacing: -0.02em; margin-bottom: 22px; }
  h1 { margin-bottom: 16px; }
  .field { display: flex; align-items: center; gap: 12px; height: 60px; padding: 0 7px 0 18px; background: rgb(255 255 255 / 0.12); border-radius: 30px; box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.08); transition: background-color 0.2s; }
  .field input { flex: 1; height: 100%; font-weight: 500; }
  .field input::placeholder { color: rgb(255 255 255 / 0.65); }
  .field:focus-within { background: rgb(255 255 255 / 0.16); box-shadow: inset 0 0 0 2px #fff; }
  .ok { display: grid; color: var(--accent); }
  .round { width: 46px; height: 46px; flex: none; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: #000; }
  #status { min-height: 40px; padding: 10px 18px 0; text-wrap: balance; }
  #status.dim { color: rgb(255 255 255 / 0.66); }
  .tiles { display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; gap: 10px; margin-top: 12px; }
  .tile { position: relative; display: flex; align-items: center; gap: 12px; padding: 14px; background: var(--card); border-radius: var(--round); text-align: left; min-width: 0; }
  .tiles .tile:not(:only-child) { flex-direction: column; align-items: flex-start; }
  .tiles .tile:not(:only-child) .text { width: 100%; }
  .tile input { position: absolute; inset: 0; opacity: 0; width: 100%; height: 100%; font-size: 0; }
  .tile:focus-within { box-shadow: 0 0 0 2px #fff; }
  .badge { width: 42px; height: 42px; flex: none; display: grid; place-items: center; border-radius: 12px; background: var(--control); }
  .lead { width: 100%; margin-top: 12px; background: var(--accent); color: #000; }
  .lead .badge { background: rgb(0 0 0 / 0.14); }
  .text { flex: 1; min-width: 0; }
  .text b { display: block; font-weight: 600; }
  .line { display: block; }
  .heading { display: flex; align-items: baseline; justify-content: space-between; margin: 32px 0 14px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 18px 16px; }
  .grid li { min-width: 0; content-visibility: auto; contain-intrinsic-height: 216px; }
  .song { display: block; width: 100%; text-align: left; }
  .all { color: var(--dim); font-weight: 600; padding: 8px 0; }
  .song:disabled { opacity: 1; }
  .song .art { aspect-ratio: 1; border-radius: 12px; }
  .over { position: absolute; inset: 0; display: grid; place-items: center; background: rgb(0 0 0 / 0.55); color: #fff; }
  .name { font-weight: 600; }
  .song .name { font-size: 15px; margin-top: 9px; }
  .empty { margin-top: 28px; display: grid; justify-items: center; text-align: center; padding: 26px 24px 30px; border-radius: 20px; background: rgb(255 255 255 / 0.035); }
  .empty p { margin-top: 4px; max-width: 290px; text-wrap: balance; }
  .stack { position: relative; width: 84px; height: 84px; margin-bottom: 18px; }
  .stack i { position: absolute; inset: 0; border-radius: 14px; display: grid; place-items: center; background: linear-gradient(145deg, #2ce072, #128a41); color: #000; box-shadow: 0 8px 24px rgb(0 0 0 / 0.35); }
  .stack i:nth-child(1) { transform: rotate(-14deg) translateX(-16px); background: #2b3d32; }
  .stack i:nth-child(2) { transform: rotate(12deg) translateX(16px); background: #1d5c38; }
</style>
