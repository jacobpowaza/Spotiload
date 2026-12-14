import { api, device, errorOf, type ApiError, type Link } from './api'
import type { Choice } from './format'
import { Item } from './item.svelte'

/** Enough to keep the network busy while leaving cores for encoding. */
const DOWNLOADS = 3
const LOOKUPS = 4

/** One row: a song that is still loading, ready, or couldn't be opened. */
export class Entry {
  readonly name: string
  readonly source: Link | File
  item = $state.raw<Item | null>(null)
  error = $state<ApiError | null>(null)

  constructor(source: Link | File) {
    this.source = source
    this.name = source instanceof File ? source.name : source.url.replace(/^https?:\/\/(www\.)?/, '')
  }
}

async function pool<T>(items: T[], size: number, work: (item: T) => Promise<void>) {
  const rest = [...items]
  await Promise.all(Array.from({ length: size }, async () => {
    for (let next = rest.shift(); next; next = rest.shift()) await work(next)
  }))
}

/** Several songs prepared, downloaded and saved together. */
export class Queue {
  entries = $state<Entry[]>([])
  format = $state<Choice>('mp3')
  quality = $state<number | null>(null)
  normalize = $state(false)
  running = $state(false)
  #closed = false

  constructor(sources: (Link | File)[]) {
    if (sources.every((s) => s instanceof File)) this.format = 'original'
    this.add(sources)
  }

  add(sources: (Link | File)[]) {
    const known = new Set(this.entries.map((e) => (e.source instanceof File ? null : e.source.url)))
    const fresh = sources.filter((s) => s instanceof File || !known.has(s.url)).map((s) => new Entry(s))
    this.entries.push(...fresh)
    // Files are read one at a time because each is held in memory while it is copied in.
    void pool(fresh.filter((e) => e.source instanceof File), 1, (e) => this.load(e))
    void pool(fresh.filter((e) => !(e.source instanceof File)), LOOKUPS, (e) => this.load(e))
  }

  async load(entry: Entry) {
    if (this.#gone(entry)) return
    entry.error = null
    try {
      let item: Item
      if (entry.source instanceof File) {
        const [opened, audio] = await api.openFile(entry.source)
        item = new Item(opened, audio)
        item.nameFrom(entry.source.name)
      } else {
        item = new Item(await api.openLink(entry.source.url))
      }
      if (this.#gone(entry)) return item.close()
      Object.assign(item, { format: this.format, quality: this.quality, normalize: this.normalize })
      entry.item = item
    } catch (e) {
      entry.error = errorOf(e)
    }
  }

  #gone(entry: Entry) {
    return this.#closed || !this.entries.some((e) => e.name === entry.name && e.source === entry.source)
  }

  get items() {
    return this.entries.flatMap((e) => (e.item ? [e.item] : []))
  }
  get loading() {
    return this.entries.filter((e) => !e.item && !e.error).length
  }
  get needFile() {
    return this.items.filter((i) => i.needsFile)
  }
  get finished() {
    return this.items.filter((i) => i.finished)
  }
  /** Songs the Download button would process now. */
  get pending() {
    return this.items.filter((i) => !i.finished && !i.needsFile && i.meta.title.trim())
  }
  /** 0–1 across the whole queue; fetching and converting count as half a song each. */
  get progress() {
    const all = [...this.finished, ...this.pending]
    const done = all.reduce((sum, i) => {
      if (i.finished) return sum + 1
      if (i.phase === 'converting') return sum + 0.5 + i.progress / 2
      return sum + (i.phase === 'fetching' ? i.progress / 2 : i.audio ? 0.5 : 0)
    }, 0)
    return all.length ? done / all.length : 0
  }

  set(change: { format?: Choice; quality?: number | null; normalize?: boolean }) {
    Object.assign(this, change)
    for (const i of this.items) {
      Object.assign(i, change)
      i.touch()
    }
  }

  async download() {
    if (this.running) return
    this.running = true
    device.working(true)
    await pool(this.pending, DOWNLOADS, async (item) => {
      if (this.#closed || !this.items.includes(item)) return
      await item.download()
    })
    device.working(false)
    this.running = false
  }

  remove(entry: Entry) {
    entry.item?.close()
    this.entries = this.entries.filter((e) => e !== entry)
  }

  close() {
    this.#closed = true
    for (const i of this.items) i.close()
  }
}
