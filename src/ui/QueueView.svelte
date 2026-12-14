<script lang="ts">
  import { api, device, errorOf } from '../lib/api'
  import type { Item } from '../lib/item.svelte'
  import { collapse, reorder, screen } from '../lib/motion'
  import { swipeDown } from '../lib/swipe'
  import type { Entry, Queue } from '../lib/queue.svelte'
  import DoneSheet from './DoneSheet.svelte'
  import Editor from './Editor.svelte'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'
  import SoundCard from './SoundCard.svelte'
  import Spinner from './Spinner.svelte'

  let { queue, notice, onclose }: { queue: Queue; notice: string; onclose: () => void } = $props()

  let editing = $state.raw<Item | null>(null)
  let sheet = $state<'done' | 'add' | 'leave' | null>(null)
  let more = $state('')
  let adding = $state(false)
  let addError = $state('')

  const songs = (n: number) => (n === 1 ? '1 song' : `${n} songs`)
  const todo = $derived(queue.pending.length)
  const covers = $derived(queue.items.flatMap((i) => (i.artwork ? [i.artwork.thumb] : [])).slice(0, 4))
  const overview = $derived.by(() => {
    const [done, files] = [queue.finished.length, queue.needFile.length]
    if (queue.loading) return `Getting details, ${queue.loading} left`
    if (done && done === queue.items.length) return 'All ready to save'
    return [done && `${done} ready`, files && `${files} ${files === 1 ? 'needs' : 'need'} a file`].filter(Boolean).join(' · ') || 'Tap a song to edit it'
  })
  const failed = $derived(queue.pending.filter((i) => i.error).length)
  const label = $derived.by(() => {
    if (queue.running) return `${queue.finished.length} of ${queue.finished.length + queue.pending.length} done`
    if (todo) return failed === todo ? `Retry ${songs(todo)}` : `Download ${songs(todo)}`
    if (queue.finished.length) return `Save ${songs(queue.finished.length)}`
    return queue.loading ? 'Getting song details…' : 'Nothing to download yet'
  })

  async function go() {
    if (!todo && queue.finished.length) return void (sheet = 'done')
    device.haptic('tap')
    await queue.download()
    // Leave the list visible when something needs attention.
    if (queue.finished.length && !queue.pending.length) {
      sheet = 'done'
      device.haptic('success')
    }
  }

  function status(e: Entry): { text: string; tone?: 'bad' | 'good' } {
    const i = e.item
    if (e.error) return { text: e.error.message, tone: 'bad' }
    if (!i) return { text: 'Getting details…' }
    if (i.error) return { text: i.error.message, tone: 'bad' }
    if (i.finished) return { text: i.meta.artist || 'Ready', tone: 'good' }
    if (i.phase === 'converting') return { text: `Saving ${Math.round(i.progress * 100)}%` }
    if (i.phase === 'fetching' && i.progress > 0.99) return { text: 'Reading audio…' }
    if (i.phase === 'fetching') return { text: `Downloading ${Math.round(i.progress * 100)}%` }
    if (i.needsFile) return { text: 'Tap to add an audio file', tone: 'bad' }
    if (!i.meta.title.trim()) return { text: 'Tap to add a title', tone: 'bad' }
    return { text: i.meta.artist || 'Unknown artist' }
  }

  function tap(e: Entry) {
    if (e.error) void queue.load(e)
    else if (e.item && !queue.running) editing = e.item
  }

  async function addLinks() {
    if (!more.trim() || adding) return
    adding = true
    addError = ''
    try {
      const found = await api.expand(more)
      if (found.links.length) {
        queue.add(found.links)
        more = ''
        sheet = null
      } else addError = found.problems[0]?.error.message ?? 'No links found in that text.'
    } catch (e) {
      addError = errorOf(e).message
    }
    adding = false
  }

  function leave() {
    if (queue.running || (queue.finished.length && queue.pending.length)) sheet = 'leave'
    else onclose()
  }

  let drag = $state(0)
  const swipe = swipeDown({
    move: (d) => (drag = d),
    dismiss: () => {
      leave()
      // Staying to ask first, so settle back under the question.
      if (sheet === 'leave') drag = 0
    },
    threshold: 120,
  })
</script>

<div class="screen" transition:screen|global={() => drag} {@attach swipe} class:dragging={drag > 0} style:transform={drag ? `translateY(${drag}px)` : null} inert={!!editing}>
  <header data-handle>
    <button class="icon-button press" aria-label="Close queue" onclick={leave}><Icon name="down" /></button>
    <button class="icon-button press" aria-label="Add more" disabled={queue.running} onclick={() => (sheet = 'add')}><Icon name="plus" /></button>
  </header>

  <div class="scroll">
    <main>
      <div class="head">
        <span class="art collage" class:four={covers.length === 4}>
          {#each covers.length === 4 ? covers : covers.slice(0, 1) as src}<img {src} alt="" />{:else}<Icon name="file" size={36} />{/each}
        </span>
        <div>
          <h1>{songs(queue.entries.length)}</h1>
          <p class="dim num">{overview}</p>
        </div>
      </div>
      {#if notice}<p class="small dim notice">{notice}</p>{/if}

      <div inert={queue.running} class:off={queue.running}>
        <SoundCard
          format={queue.format} quality={queue.quality} normalize={queue.normalize}
          note="For every song" original="No conversion, each song stays as it is" loudness="Makes every song equally loud"
          onpick={(format, quality) => queue.set({ format, quality })}
          onnormalize={(normalize) => queue.set({ normalize })}
        />
      </div>

      <ul>
        {#each queue.entries as e (e)}
          {@const s = status(e)}
          {@const active = !!e.item && e.item.phase !== 'idle'}
          <li animate:reorder in:collapse out:collapse>
            <button class="song press" disabled={!e.item && !e.error} onclick={() => tap(e)}>
              <span class="art">
                {#if e.item?.artwork}<img src={e.item.artwork.thumb} alt="" />{:else if e.item || e.error}<Icon name="file" size={20} />{/if}
                {#if active || (!e.item && !e.error)}<span class="over"><Spinner size={20} /></span>{/if}
              </span>
              <span class="text">
                <span class="clip name">{e.item?.meta.title || e.name}</span>
                <span class="small clip num" class:dim={s.tone !== 'bad'} class:bad={s.tone === 'bad'}>{s.text}</span>
              </span>
            </button>
            {#if e.item?.finished}<span class="icon-button" aria-label="Done"><span class="tick"><Icon name="check" size={14} /></span></span>
            {:else if e.error}<button class="icon-button press" aria-label="Try {e.name} again" onclick={() => queue.load(e)}><Icon name="retry" size={20} /></button>{/if}
            {#if !queue.running && !e.item?.finished && !active && (e.item || e.error)}<button class="icon-button press dim" aria-label="Remove {e.item?.meta.title || e.name}" onclick={() => queue.remove(e)}><Icon name="close" size={18} /></button>{/if}
          </li>
        {/each}
      </ul>
    </main>
  </div>

  <footer class="dock">
    <button class="pill accent wide press go num" class:busy={queue.running} disabled={queue.running || (!todo && !queue.finished.length)} onclick={go}>
      {#if queue.running}<span class="fill" style:transform="scaleX({queue.progress})"></span>{/if}
      <span class="label">{label}</span>
    </button>
  </footer>
</div>

{#if editing}
  <Editor item={editing} queued onclose={() => (editing = null)} />
{/if}

{#if sheet === 'done'}
  <DoneSheet items={queue.finished} onclose={() => (sheet = null)} onnext={onclose} />
{:else if sheet === 'leave'}
  <Sheet title="Close this queue?" onclose={() => (sheet = null)}>
    <h2>Close this queue?</h2>
    <p class="dim ask">{queue.running ? 'Downloads will stop. Finished songs stay in your library.' : 'Finished songs stay in your library, so you can save them later.'}</p>
    <button class="pill plain wide press" onclick={onclose}>Close queue</button>
    <button class="pill wide press" onclick={() => (sheet = null)}>Keep going</button>
  </Sheet>
{:else if sheet === 'add'}
  <Sheet title="Add more songs" onclose={() => (sheet = null)}>
    <h2>Add more songs</h2>
    <textarea bind:value={more} rows="4" placeholder="Paste links, sets or playlists" aria-label="Links to add" autocomplete="off" autocapitalize="off" spellcheck="false"></textarea>
    {#if addError}<p class="small bad" role="alert">{addError}</p>{/if}
    <button class="pill accent wide press" disabled={adding || !more.trim()} onclick={addLinks}>{adding ? 'Looking…' : 'Add links'}</button>
    <label class="pill quiet wide press pick">
      Choose audio files
      <input type="file" multiple accept="audio/*,.mp3,.m4a,.flac,.wav,.ogg,.aiff" onchange={(e) => { const f = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ''; if (f.length) { queue.add(f); sheet = null } }} />
    </label>
  </Sheet>
{/if}

<style>
  .screen { position: fixed; inset: 0; background: radial-gradient(130% 380px at 15% -60px, #1d6b3f, transparent), var(--bg); display: flex; flex-direction: column; transition: transform 0.32s var(--spring); }
  .screen.dragging { transition: none; }
  header { flex: none; display: flex; justify-content: space-between; padding: calc(var(--top) + 4px) 8px 0; }
  .screen > .scroll { flex: 1; min-height: 0; }
  main { max-width: 520px; margin: 0 auto; padding: 8px var(--side) 40px; }
  .head { display: flex; align-items: center; gap: 18px; margin-bottom: 22px; }
  .head div { min-width: 0; }
  .collage { width: 104px; height: 104px; border-radius: 12px; box-shadow: 0 12px 32px rgb(0 0 0 / 0.4); }
  .four { grid-template: 1fr 1fr / 1fr 1fr; }
  .head p { margin-top: 4px; }
  .notice { padding: 0 4px 14px; }
  .off { opacity: 0.5; }
  ul { margin-top: 14px; }
  li { display: flex; align-items: center; margin-right: -10px; content-visibility: auto; contain-intrinsic-height: 68px; }
  .song { flex: 1; min-width: 0; display: flex; align-items: center; gap: 14px; padding: 8px 10px 8px 0; text-align: left; }
  .song .art { width: 52px; height: 52px; }
  .over { position: absolute; inset: 0; display: grid; place-items: center; background: rgb(0 0 0 / 0.55); color: #fff; }
  .text { flex: 1; min-width: 0; }
  .name { font-weight: 600; }
  .tick { width: 24px; height: 24px; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: #000; }
  .ask { margin: 8px 0 20px; }
  textarea { display: block; width: 100%; margin: 14px 0 12px; padding: 14px; border: 0; border-radius: 14px; background: var(--control); color: inherit; font: inherit; resize: none; outline: 0; -webkit-user-select: text; user-select: text; }
  textarea:focus { box-shadow: 0 0 0 2px #fff; }
  .small.bad[role='alert'] { padding-bottom: 12px; }
  .pick { position: relative; }
  .pick input { position: absolute; inset: 0; opacity: 0; width: 100%; font-size: 0; }
</style>
