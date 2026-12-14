import { api, device, errorOf, type ApiError, type AudioDetails, type Finished, type LocalFile, type Metadata, type Opened, type Options, type Reopened, type Song, type Track } from './api'
import { resolve, type Choice } from './format'
import { makeArtwork, type Artwork } from './image'
import { library } from './library.svelte'

/** Where a value came from. Later sources replace earlier ones; nothing replaces the user. */
const enum From {
  Nothing,
  Page,
  Catalog,
  File,
  User,
}

type Field = keyof Metadata

const ID_POLL = 120

/** One song being prepared, from opened link to finished file. */
export class Item {
  readonly id: number
  readonly track: Track | null
  /** The library entry this came from or was kept as. */
  song = $state.raw<Song | null>(null)
  /** Opened from the library rather than made just now. */
  reopened = false
  /** The copy in Spotify's folder that saving updates. */
  readonly file: LocalFile | null
  /** True once something differs from what was last finished. */
  changed = $state(false)
  meta = $state<Metadata>({ title: '', artist: '', album: '', genre: '', year: null, track: null })
  artwork = $state.raw<Artwork | null>(null)
  audio = $state.raw<AudioDetails | null>(null)
  previewUrl = $state<string | null>(null)

  format = $state<Choice>('mp3')
  quality = $state<number | null>(null)
  normalize = $state(false)
  start = $state(0)
  end = $state(0)

  phase = $state<'idle' | 'fetching' | 'converting'>('idle')
  progress = $state(0)
  error = $state<ApiError | null>(null)
  finished = $state.raw<Finished | null>(null)

  #from: Partial<Record<Field, From>> = {}
  #artFrom = From.Nothing
  #closed = false
  #fetching: Promise<void> | null = null
  #previewing = false

  constructor(opened: Opened, audio?: AudioDetails, file: LocalFile | null = null) {
    this.id = opened.id
    this.file = file
    this.reopened = !!file
    this.track = opened.track
    if (this.track) {
      this.#fill(this.track.metadata, From.Page)
      if (this.track.artwork) void this.#art(this.track.artwork, From.Page)
      void this.#lookup()
    }
    if (audio) {
      // Someone opening a file usually wants to change its details, not its audio.
      if (audio.format) this.format = 'original'
      this.#loaded(audio)
      if (file) this.nameFrom(file.name.replace(/^.*\//, ''))
    }
  }

  /** A song from the library, exactly as it was left. */
  static reopen({ id, audio, song, cover }: Reopened, file: LocalFile | null): Item {
    const item = new Item({ id, track: null }, undefined, file)
    item.song = song
    item.reopened = true
    item.meta = { ...song.metadata }
    for (const field of Object.keys(item.meta) as Field[]) item.#from[field] = From.User
    item.#artFrom = From.User
    item.#loaded(audio)
    const { start, end, format, quality, normalize } = song.options
    Object.assign(item, { start, end: end ?? audio.duration, format, quality, normalize })
    if (cover) void fetch(cover).then(async (r) => item.#art(await r.blob(), From.User)).catch(() => {})
    return item
  }

  /** Called when the editor appears. A queue of songs stays light by loading previews only on demand. */
  async show() {
    if (!this.audio && !this.error && this.track?.access === 'open') void this.fetch()
    await this.#preview()
  }

  get needsFile() {
    return !this.audio && (!this.track || this.track.access === 'attach')
  }
  get trimmed() {
    return !!this.audio && (this.start > 0.01 || this.end < this.audio.duration - 0.01)
  }

  /** Call after any change that makes the finished file out of date. */
  touch() {
    this.finished = null
    this.changed = true
  }

  edited(field: Field) {
    this.#from[field] = From.User
    this.touch()
  }

  /** Uses a file's name as a last resort, so tags and lookups can still replace it. */
  nameFrom(filename: string) {
    if (!this.meta.title) this.#fill({ ...this.meta, title: filename.replace(/\.[^.]+$/, '') }, From.Nothing)
  }

  #fill(m: Metadata, from: From) {
    for (const key of Object.keys(m) as Field[]) {
      if (m[key] && (this.#from[key] ?? From.Nothing) <= from) {
        ;(this.meta as unknown as Record<string, unknown>)[key] = m[key]
        this.#from[key] = from
      }
    }
  }

  async #art(source: string | Blob, from: From): Promise<void> {
    try {
      const art = await makeArtwork(typeof source === 'string' ? await api.image(source) : source)
      if (!this.#closed && this.#artFrom <= from) {
        this.artwork = art
        this.#artFrom = from
      }
    } catch (e) {
      // Automatic artwork is a bonus; only a cover the user picked is worth an error.
      if (from === From.User) throw e
    }
  }

  async setArtwork(source: string | Blob) {
    await this.#art(source, From.User)
    this.touch()
  }

  async #lookup() {
    const { title, artist } = this.meta
    if (!title) return
    const match = await api.lookup(title, artist, this.audio?.duration ?? this.track?.duration ?? null).catch(() => null)
    if (!match || this.#closed) return
    this.#fill(match.metadata, From.Catalog)
    if (match.artwork) void this.#art(match.artwork, From.Catalog)
  }

  #loaded(audio: AudioDetails) {
    this.audio = audio
    this.finished = null
    this.#dropPreview()
    this.start = 0
    this.end = audio.duration
    this.error = null
    const before = `${this.meta.title}|${this.meta.artist}`
    if (audio.embedded) this.#fill(audio.embedded, From.File)
    if (audio.cover) void fetch(audio.cover).then(async (r) => this.#art(await r.blob(), From.File))
    // Search again when the file told us something the page didn't. Songs from the library are
    // left alone: what they say now may be on purpose.
    if (!this.reopened && (`${this.meta.title}|${this.meta.artist}` !== before || !this.track?.duration)) void this.#lookup()
  }

  async #preview() {
    const audio = this.audio
    if (!audio || this.previewUrl || this.#previewing) return
    this.#previewing = true
    const bytes = await api.preview(this.id).catch(() => null)
    this.#previewing = false
    if (!bytes || this.#closed || audio !== this.audio) return
    const type = { MP3: 'audio/mpeg', FLAC: 'audio/flac', PCM: 'audio/wav' }[audio.codec] ?? 'audio/mp4'
    this.previewUrl = URL.createObjectURL(new Blob([bytes], { type }))
  }

  #dropPreview() {
    if (this.previewUrl) URL.revokeObjectURL(this.previewUrl)
    this.previewUrl = null
  }

  /** Called when the editor goes away but the song stays in the queue. */
  hide() {
    this.#dropPreview()
  }

  async #run<T>(phase: 'fetching' | 'converting', work: Promise<T>): Promise<T | undefined> {
    this.phase = phase
    this.progress = 0
    this.error = null
    const timer = setInterval(async () => {
      const p = await api.progress(this.id).catch(() => 0)
      if (this.phase === phase) this.progress = Math.max(this.progress, p)
    }, ID_POLL)
    try {
      return await work
    } catch (e) {
      if (!this.#closed) {
        this.error = errorOf(e)
        device.haptic('error')
      }
    } finally {
      clearInterval(timer)
      this.phase = 'idle'
    }
  }

  /** Downloads the source. Safe to call again while one is running. */
  fetch(): Promise<void> {
    this.#fetching ??= (async () => {
      const audio = await this.#run('fetching', api.fetch(this.id))
      if (audio && !this.#closed) this.#loaded(audio)
      this.#fetching = null
    })()
    return this.#fetching
  }

  async attach(file: File) {
    const audio = await this.#run('fetching', api.attach(this.id, file))
    if (audio && !this.#closed) this.#loaded(audio)
  }

  async download(): Promise<Finished | null> {
    if (!this.audio) await this.fetch()
    if (!this.audio || this.#closed) return null
    const options: Options = {
      format: resolve(this.format, this.audio),
      quality: this.quality,
      start: this.trimmed ? this.start : 0,
      end: this.trimmed ? this.end : null,
      normalize: this.normalize,
    }
    const metadata = $state.snapshot(this.meta)
    // A file's own cover goes back exactly as it was unless the user picked another.
    const own = this.file && this.#artFrom !== From.User ? this.audio.cover : null
    const [cover, thumb] = [own ?? this.artwork?.url, this.artwork?.thumb].map((u) => u?.split(',')[1] ?? null) as [string | null, string | null]
    this.changed = false
    const result = await this.#run('converting', api.convert(this.id, { options, metadata, cover }))
    if (!result) this.changed = true
    // An edit made while converting leaves the file out of date.
    this.finished = this.changed ? null : (result ?? null)
    if (!result || this.#closed) return null
    const { url, note } = this.track ?? this.song ?? { url: '', note: '' }
    // Changing only the details of a file loses nothing. Otherwise keep the source, so the change
    // can be undone; without that, the only original must not be replaced.
    if (!this.file || this.song || !result.untouched || this.trimmed) {
      try {
        this.song = await api.keep(this.id, { metadata, options, url, note, cover, thumb })
      } catch (e) {
        console.error(e)
        if (this.file) {
          this.finished = null
          this.changed = true
          this.error = { kind: 'internal', message: 'There isn’t room to keep the original, so nothing was changed.' }
          return null
        }
        // A new song can still be saved, for example when storage is nearly full.
      }
    }
    void library.load()
    if (this.finished && !this.file) device.haptic('success')
    return this.finished
  }

  /** Writes changes back to the file in Spotify's folder. */
  async update(): Promise<boolean> {
    if (!this.finished && !(await this.download())) return false
    try {
      await device.saveToFolder([this.id], true)
    } catch (e) {
      this.error = errorOf(e)
      device.haptic('error')
      await library.load()
      return false
    }
    device.haptic('success')
    void library.load()
    return true
  }

  close() {
    this.#closed = true
    this.#dropPreview()
    void api.close(this.id).catch(() => {})
  }
}
