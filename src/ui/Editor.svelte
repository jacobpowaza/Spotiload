<script lang="ts">
  import { device } from '../lib/api'
  import { codec, outcome } from '../lib/format'
  import type { Item } from '../lib/item.svelte'
  import { screen } from '../lib/motion'
  import { swipeDown } from '../lib/swipe'
  import CoverSheet from './CoverSheet.svelte'
  import DoneSheet from './DoneSheet.svelte'
  import Icon from './Icon.svelte'
  import Player from './Player.svelte'
  import Sheet from './Sheet.svelte'
  import SoundCard from './SoundCard.svelte'
  import Spinner from './Spinner.svelte'

  /** In a queue the editor only edits; downloading happens for the whole queue at once. */
  let { item, queued: inQueue = false, cover = false, onclose }: {
    item: Item
    queued?: boolean
    /** Starts with the cover search open. */
    cover?: boolean
    onclose: (result?: 'updated') => void
  } = $props()

  // svelte-ignore state_referenced_locally
  let sheet = $state<'cover' | 'done' | 'leave' | null>(cover ? 'cover' : null)
  let scrolled = $state(false)
  let queued = $state(false)
  let playing = $state(false)
  let player = $state<ReturnType<typeof Player>>()
  let picker: HTMLInputElement
  let title: HTMLInputElement

  const busy = $derived(queued || item.phase === 'converting')
  const label = $derived.by(() => {
    if (item.needsFile) return item.phase === 'fetching' ? 'Reading file…' : 'Add audio file'
    if (busy) return item.phase === 'converting' ? `Saving ${Math.round(item.progress * 100)}%` : `Downloading ${Math.round(item.progress * 100)}%`
    if (inQueue) return 'Done'
    if (item.file) return 'Save changes'
    if (item.finished) return 'Save'
    if (item.reopened) return item.changed ? 'Save changes' : 'Save a copy'
    return item.track ? 'Download' : 'Save'
  })
  $effect(() => {
    void item.audio
    void item.show()
  })
  $effect(() => () => item.hide())

  const loudness = $derived.by(() => {
    const db = item.audio?.normalize_db
    if (db === undefined) return 'Matches Spotify’s usual loudness'
    if (Math.abs(db) < 0.5) return 'Already at Spotify’s usual loudness'
    return `${db > 0 ? 'Quieter' : 'Louder'} than usual, adjusts by ${db > 0 ? '+' : '−'}${Math.abs(db).toFixed(1)} dB`
  })
  const source = $derived([item.track?.note ?? item.song?.note, item.audio && codec(item.audio)].filter(Boolean).join(' · '))

  async function download() {
    if (item.needsFile) return picker.click()
    if (inQueue) return onclose()
    if (busy) return
    device.haptic('tap')
    if (item.file) {
      queued = true
      const updated = await item.update()
      queued = false
      if (updated) onclose('updated')
      // The changes are ready but the folder isn't, so offer other places to save them.
      else if (item.finished) sheet = 'done'
      return
    }
    if (!item.finished) {
      queued = true
      await item.download()
      queued = false
    }
    if (item.finished) sheet = 'done'
  }

  function leave() {
    if (item.reopened && item.changed) sheet = 'leave'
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

  function number(e: Event & { currentTarget: HTMLInputElement }, field: 'year' | 'track') {
    const digits = e.currentTarget.value.replace(/\D/g, '')
    e.currentTarget.value = digits
    item.meta[field] = digits ? Number(digits) : null
    item.edited(field)
  }
</script>

{#snippet text(field: 'artist' | 'album' | 'genre', name: string)}
  <label class="row">
    <span class="dim">{name}</span>
    <input bind:value={item.meta[field]} oninput={() => item.edited(field)} placeholder="Add {name.toLowerCase()}" autocomplete="off" enterkeyhint="done" />
  </label>
{/snippet}

<div class="screen" transition:screen|global={() => drag} {@attach swipe} class:dragging={drag > 0} style:transform={drag ? `translateY(${drag}px)` : null} style:--tint={item.artwork?.tint ?? '50 50 50'}>
  <div class="scroll" onscroll={(e) => (scrolled = e.currentTarget.scrollTop > 20)}>
    <div class="wash">{#if item.artwork}{#key item.artwork}<img src={item.artwork.thumb} alt="" />{/key}{/if}</div>
    <header class:scrolled data-handle>
      <button class="icon-button press" aria-label="Close" onclick={leave}><Icon name="down" /></button>
      <p class="small clip">{item.reopened ? 'Edit song' : item.track ? item.track.label : 'Your file'}</p>
      <span class="icon-button"></span>
    </header>

    <main>
      <button class="cover press" onclick={() => (sheet = 'cover')} aria-label="Change cover art">
        <span class="art">{#if item.artwork}<img src={item.artwork.url} alt="Cover art" />{:else}<Icon name="file" size={72} />{/if}</span>
        <span class="change small"><Icon name="photo" size={16} /> {item.artwork ? 'Change' : 'Add cover'}</span>
      </button>

      <div class="hero">
        <button class="names" onclick={() => title.focus()} aria-label="Edit title">
          <span class="title">{item.meta.title || 'Untitled'}</span>
          <span class="dim clip">{item.meta.artist || 'Unknown artist'}</span>
        </button>
        {#if !item.needsFile}
          <button class="play press" aria-label={playing ? 'Pause' : 'Play'} disabled={!item.previewUrl} onclick={() => player?.toggle()}>
            {#if item.previewUrl || item.error}<Icon name={playing ? 'pause' : 'play'} size={26} />{:else}<Spinner />{/if}
          </button>
        {/if}
      </div>

      {#if item.needsFile}
        <p class="notice">{item.track?.note ?? 'Add an audio file to continue.'}</p>
      {:else}
        <Player bind:this={player} bind:playing {item} />
      {/if}

      <section class="card" aria-label="Details">
        <label class="row">
          <span class="dim">Title</span>
          <input bind:this={title} bind:value={item.meta.title} oninput={() => item.edited('title')} placeholder="Add title" autocomplete="off" enterkeyhint="done" />
        </label>
        {@render text('artist', 'Artist')}
        {@render text('album', 'Album')}
        {@render text('genre', 'Genre')}
        <div class="pair">
          <label class="row"><span class="dim">Year</span><input inputmode="numeric" maxlength="4" value={item.meta.year ?? ''} oninput={(e) => number(e, 'year')} placeholder="Add year" /></label>
          <label class="row"><span class="dim">Track</span><input inputmode="numeric" maxlength="3" value={item.meta.track ?? ''} oninput={(e) => number(e, 'track')} placeholder="No." /></label>
        </div>
      </section>

      <SoundCard
        format={item.format} quality={item.quality} normalize={item.normalize} {loudness}
        note={outcome(item.audio, item.format, item.quality, item.normalize, item.trimmed)}
        original={item.audio ? codec(item.audio) : 'Same format as the source'}
        onpick={(f, q) => { item.format = f; item.quality = q; item.touch() }}
        onnormalize={(on) => { item.normalize = on; item.touch() }}
      />

      {#if source && !item.needsFile}<p class="small dim source">{source}</p>{/if}
    </main>
  </div>

  <footer class="dock">
    {#if item.error}<p class="bad small" role="alert">{item.error.message}{#if item.error.kind === 'attach'}&nbsp;<button class="add" onclick={() => picker.click()}>Add a file</button>{/if}</p>{/if}
    <button class="pill accent wide press go num" class:busy disabled={busy || (item.needsFile && item.phase === 'fetching') || (!item.needsFile && !item.meta.title.trim()) || (!!item.file && !item.changed && !item.finished)} onclick={download}>
      {#if busy}<span class="fill" style:transform="scaleX({item.progress})"></span>{/if}
      <span class="label">{label}</span>
    </button>
  </footer>
  <input bind:this={picker} class="hidden" type="file" accept="audio/*,.mp3,.m4a,.flac,.wav,.ogg,.aiff" tabindex="-1" aria-hidden="true"
    onchange={(e) => { const f = e.currentTarget.files?.[0]; e.currentTarget.value = ''; if (f) void item.attach(f) }} />
</div>

{#if sheet === 'cover'}
  <CoverSheet {item} onclose={() => (sheet = null)} />
{:else if sheet === 'done' && item.finished}
  <DoneSheet items={[item]} onclose={() => (sheet = null)} onnext={() => onclose()} />
{:else if sheet === 'leave'}
  <Sheet title="Discard your changes?" onclose={() => (sheet = null)}>
    <h2>Discard your changes?</h2>
    <p class="dim ask">The song stays as it was.</p>
    <button class="pill plain wide press" onclick={() => onclose()}>Discard</button>
    <button class="pill wide press" onclick={() => (sheet = null)}>Keep editing</button>
  </Sheet>
{/if}

<style>
  .screen { position: fixed; inset: 0; background: var(--bg); display: flex; flex-direction: column; transition: transform 0.32s var(--spring); }
  .screen.dragging { transition: none; }
  .screen > .scroll { flex: 1; min-height: 0; position: relative; }
  .wash { position: absolute; inset: 0 0 auto; height: 620px; overflow: hidden; background: rgb(var(--tint) / 0.75); transition: background-color 0.5s; pointer-events: none; }
  .wash img { position: absolute; inset: -20%; width: 140%; height: 140%; filter: blur(50px) saturate(1.5) brightness(0.6); animation: appear 0.6s ease; }
  .wash::after { content: ''; position: absolute; inset: 0; background: linear-gradient(rgb(14 14 14 / 0.15), rgb(14 14 14 / 0.55) 55%, var(--bg)); }
  header { position: sticky; top: 0; z-index: 2; display: flex; align-items: center; padding: calc(var(--top) + 4px) 8px 0; transition: background-color 0.2s; }
  .scrolled { background: rgb(14 14 14 / 0.75); -webkit-backdrop-filter: blur(20px); backdrop-filter: blur(20px); }
  header p { flex: 1; text-align: center; font-weight: 600; }
  main { position: relative; max-width: 480px; margin: 0 auto; padding: 12px var(--side) 40px; display: grid; gap: 14px; }
  main > :global(*) { min-width: 0; }
  .cover { position: relative; width: min(100%, 38vh); margin: 0 auto; }
  .cover .art { width: 100%; aspect-ratio: 1; border-radius: 14px; box-shadow: 0 20px 60px rgb(0 0 0 / 0.55); }
  .change { position: absolute; right: 12px; bottom: 12px; display: flex; align-items: center; gap: 6px; padding: 8px 13px; border-radius: 99px; background: rgb(20 20 20 / 0.6); -webkit-backdrop-filter: blur(16px); backdrop-filter: blur(16px); font-weight: 600; }
  .hero { display: flex; align-items: center; gap: 16px; margin-top: 8px; min-height: 60px; }
  .names { flex: 1; min-width: 0; text-align: left; }
  .title { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; font-size: 25px; font-weight: 800; letter-spacing: -0.03em; line-height: 1.18; }
  .names .dim { margin-top: 3px; font-size: 16px; color: rgb(255 255 255 / 0.72); }
  .play { width: 58px; height: 58px; flex: none; border-radius: 50%; background: #fff; color: #000; display: grid; place-items: center; box-shadow: 0 6px 20px rgb(0 0 0 / 0.3); }
  .play:disabled { opacity: 0.7; }
  .notice { padding: 14px 16px; border-radius: var(--round); background: rgb(0 0 0 / 0.35); font-size: 15px; }
  .row { display: flex; align-items: center; min-height: 50px; padding: 0 16px; }
  .row > .dim { width: 68px; flex: none; }
  .row input { flex: 1; width: 0; min-height: 48px; text-overflow: ellipsis; font-weight: 500; }
  .row:focus-within { background: rgb(255 255 255 / 0.05); }
  .pair { display: grid; grid-template-columns: 1fr 1fr; }
  .pair .row + .row { border-left: 1px solid var(--line); }
  .pair .row > .dim { width: 52px; }
  .pair .row:first-child > .dim { width: 68px; }
  .source { text-align: center; }
  .add { font-weight: 700; text-decoration: underline; color: var(--text); padding: 6px 0; }
  .hidden { display: none; }
  .ask { margin: 8px 0 20px; }
</style>
