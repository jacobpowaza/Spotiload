import { api, device, errorOf, type Folder, type LocalFile, type Song } from './api'
import { thumbnail } from './image'

/** One song in the library: a file in Spotify's folder, a song kept by the app, or both. */
export interface Row {
  id: string
  title: string
  artist: string
  album: string
  duration: number | null
  bytes: number
  updated: number
  file: LocalFile | null
  song: Song | null
}

const stem = (path: string) => path.replace(/^.*\//, '').replace(/\.[^.]+$/, '')

class Library {
  /** Songs finished in the app, kept on the device with their source audio. */
  songs = $state.raw<Song[]>([])
  files = $state.raw<LocalFile[]>([])
  folder = $state.raw<Folder>({ linked: false, name: null })
  loaded = $state(false)
  problem = $state('')
  #covers = new Map<string, { updated: number; url: Promise<string | null> }>()
  #turn = 0
  #reading = 0
  #waiting: (() => void)[] = []

  /** Songs in Spotify's folder, newest first. */
  inSpotify = $derived.by(() => {
    const songs = new Map(this.songs.map((s) => [s.key, s]))
    return this.files.map((f): Row => {
      const { title, artist, album } = f.metadata
      const row = { title: title || stem(f.name), artist, album, duration: f.duration || null }
      return { id: `file:${f.name}`, ...row, bytes: f.bytes, updated: f.updated, file: f, song: songs.get(f.song ?? '') ?? null }
    })
  })
  /** Songs made in the app that have no copy in the folder. */
  elsewhere = $derived.by(() => {
    const there = new Set(this.files.map((f) => f.song))
    return this.songs.filter((s) => !there.has(s.key)).map((s) => this.#row(s))
  })
  /** The last few songs made in the app. */
  recent = $derived.by(() => {
    const there = new Map(this.inSpotify.map((r) => [r.song?.key, r]))
    return this.songs.slice(0, 4).map((s) => there.get(s.key) ?? this.#row(s))
  })

  #row(song: Song): Row {
    const { title, artist, album } = song.metadata
    return { id: `song:${song.key}`, title, artist, album, duration: null, bytes: song.bytes, updated: song.updated, file: null, song }
  }

  async load() {
    const turn = ++this.#turn
    let problem = ''
    let folder = await device.folder().catch(() => this.folder)
    const [songs, files] = await Promise.all([
      api.library().catch(() => this.songs),
      folder.linked ? api.files().catch((e) => void (problem = errorOf(e).message)) : [],
    ])
    // A folder that has gone unlinks itself.
    if (problem) folder = await device.folder().catch(() => folder)
    if (turn !== this.#turn) return
    Object.assign(this, { songs, files: files ?? [], folder, problem, loaded: true })
  }

  async link() {
    this.folder = await device.linkFolder()
    if (this.folder.linked) await this.load()
    return this.folder.linked
  }

  async unlink() {
    this.folder = await device.unlinkFolder()
    await this.load()
  }

  /** A URL for the cover, or null if the song has none. */
  cover(row: Row): Promise<string | null> {
    const known = this.#covers.get(row.id)
    if (known?.updated === row.updated) return known.url
    void known?.url.then((url) => url && URL.revokeObjectURL(url))
    const url = this.#read(row).catch(() => null)
    this.#covers.set(row.id, { updated: row.updated, url })
    return url
  }

  async #read({ file, song }: Row): Promise<string | null> {
    // Covers in files can be large, so only a few are in memory at a time.
    if (this.#reading >= 3) await new Promise<void>((go) => this.#waiting.push(go))
    this.#reading++
    try {
      const data = song ? await api.thumb(song.key) : await api.fileCover(file!.name)
      if (!data.byteLength) return null
      const blob = new Blob([data])
      return URL.createObjectURL(song ? blob : await thumbnail(blob))
    } finally {
      this.#reading--
      this.#waiting.shift()?.()
    }
  }

  async remove({ file, song }: Row) {
    if (file) await api.deleteFile(file.name)
    else if (song) await api.forget(song.key)
    await this.load()
  }

  async forgetAll() {
    for (const { key } of this.songs) await api.forget(key)
    await this.load()
  }
}

export const library = new Library()
