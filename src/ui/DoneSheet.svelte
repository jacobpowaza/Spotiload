<script lang="ts">
  import { device, errorOf, native } from '../lib/api'
  import { megabytes } from '../lib/format'
  import type { Item } from '../lib/item.svelte'
  import { library } from '../lib/library.svelte'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'

  let { items, onclose, onnext }: { items: Item[]; onclose: () => void; onnext: () => void } = $props()

  let saved = $state(false)
  let busy = $state(false)
  let message = $state('')
  const files = $derived(items.flatMap((i) => (i.finished ? [{ id: i.id, ...i.finished }] : [])))
  const ids = $derived(files.map((f) => f.id))
  const many = $derived(files.length > 1)
  const covers = $derived(items.flatMap((i) => (i.artwork ? [i.artwork.thumb] : [])).slice(0, 4))
  const size = $derived(megabytes(files.reduce((sum, f) => sum + f.bytes, 0)))
  const folder = $derived(library.folder)
  const there = new Set(library.files.map((f) => f.song))
  // Read once: saving records the copy, which shouldn't reword the sheet.
  // svelte-ignore state_referenced_locally
  const updating = library.folder.linked && items.some((i) => i.file || (i.song && there.has(i.song.key)))

  async function run(work: () => Promise<boolean>) {
    if (busy) return
    busy = true
    message = ''
    try {
      if (await work()) {
        saved = true
        device.haptic('success')
        void library.load()
      }
    } catch (e) {
      message = errorOf(e).message
      device.haptic('error')
      // A moved or deleted folder unlinks itself, so fall back to the picker.
      await library.load()
    }
    busy = false
  }

  const pick = () => run(() => device.exportFiles(files))
  const direct = (replace: boolean) => run(async () => { await device.saveToFolder(ids, replace); return true })
  const link = () =>
    run(async () => {
      if (!(await library.link())) return false
      await device.saveToFolder(ids, true)
      return true
    })
</script>

<Sheet title={saved ? 'Saved' : 'Ready to save'} {onclose}>
  <div class="head">
    <span class="cover">
      <span class="art" class:four={covers.length === 4}>
        {#each covers.length === 4 ? covers : covers.slice(0, 1) as src}<img {src} alt="" />{:else}<Icon name="file" size={40} />{/each}
      </span>
      {#if saved}<span class="tick"><Icon name="check" size={24} /></span>{/if}
    </span>
    <h2>{saved ? (updating ? 'Updated' : 'Saved') : 'Ready to save'}</h2>
    <p class="clip">{many ? `${files.length} songs` : items[0]?.meta.title}</p>
    <p class="small dim num">{files[0]?.format.toUpperCase()} · {size}{!many && files[0]?.untouched ? ' · original audio' : ''}</p>
  </div>

  {#if saved}
    <p class="dim tip">
      {many ? 'Find them' : 'Find it'} in Spotify under Your Library, in <b>Local Files</b>. First time? In Spotify go to
      <b>Settings and privacy</b>, then <b>Apps and devices</b>, and turn on <b>Local audio files</b>.
    </p>
    {#if native}<button class="pill accent wide press" onclick={() => device.openSpotify().catch((e) => (message = errorOf(e).message))}>Open Spotify</button>{/if}
    <button class="pill wide press" class:quiet={native} class:accent={!native} onclick={onnext}>Done</button>
  {:else if folder.linked}
    {#if updating}<p class="dim tip">This replaces the {many ? 'copies' : 'copy'} you saved to {folder.name} before.</p>{/if}
    <button class="pill accent wide press" disabled={busy} onclick={() => direct(true)}>{updating ? 'Update in' : 'Save to'} {folder.name ?? 'Spotify'}</button>
    {#if updating}<button class="pill quiet wide press" disabled={busy} onclick={() => direct(false)}>Keep both</button>{/if}
    <button class="pill wide press" disabled={busy} onclick={pick}>Choose another place</button>
  {:else}
    <p class="dim tip">
      In Files, go to <b>Browse</b>, then <b>On My iPhone</b>, and pick the <b>Spotify</b> folder.{many ? ' All your songs are saved there at once.' : ''}
      {#if items.some((i) => i.reopened)}If you saved this song before, delete the old copy there.{/if}
    </p>
    <button class="pill accent wide press" disabled={busy} onclick={pick}>Save to Files</button>
    <button class="pill quiet wide press" disabled={busy} onclick={link}>Always save to one folder</button>
  {/if}
  {#if message}<p class="bad error" role="alert">{message}</p>{/if}
</Sheet>

<style>
  .head { text-align: center; margin: 4px 0 18px; }
  .cover { display: block; position: relative; width: 148px; margin: 0 auto 18px; }
  .art { width: 148px; height: 148px; border-radius: 12px; box-shadow: 0 12px 36px rgb(0 0 0 / 0.5); }
  .four { grid-template: 1fr 1fr / 1fr 1fr; }
  .tick { position: absolute; right: -14px; bottom: -14px; width: 48px; height: 48px; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: #000; border: 4px solid var(--raised); animation: pop 0.35s cubic-bezier(0.3, 1.6, 0.5, 1); }
  .head p.clip { margin-top: 4px; }
  .tip { margin-bottom: 18px; font-size: 15px; text-align: center; text-wrap: pretty; }
  .tip b { color: var(--text); font-weight: 600; }
  .error { text-align: center; margin-top: 12px; }
  @keyframes pop { from { transform: scale(0); } }
</style>
