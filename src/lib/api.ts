import { invoke, isTauri } from '@tauri-apps/api/core'

export type Service = 'youtube' | 'soundcloud' | 'archive' | 'audius' | 'direct'
export type Access = 'open' | 'attach'
export type Format = 'mp3' | 'm4a' | 'flac' | 'wav'

export interface Metadata {
  title: string
  artist: string
  album: string
  genre: string
  year: number | null
  track: number | null
}
export interface Link {
  service: Service
  label: string
  url: string
  has_audio: boolean
  collection: boolean
}
export interface Expanded {
  links: Link[]
  problems: { url: string; error: ApiError }[]
  dropped: number
}
export interface Track {
  service: Service
  label: string
  url: string
  metadata: Metadata
  duration: number | null
  artwork: string | null
  access: Access
  note: string
}
export interface AudioDetails {
  duration: number
  peaks: number[]
  lufs: number | null
  normalize_db: number
  codec: string
  kbps: number | null
  lossless: boolean
  sample_rate: number
  /** The format that keeps this audio as it is. */
  format: Format | null
  embedded: Metadata | null
  cover: string | null
}
export interface Opened {
  id: number
  track: Track | null
}
export interface Cover {
  thumb: string
  full: string
  title: string
  subtitle: string
}
export interface Options {
  format: Format
  quality: number | null
  start: number
  end: number | null
  normalize: boolean
}
export interface Job {
  options: Options
  metadata: Metadata
  cover: string | null
}
export interface Finished {
  filename: string
  bytes: number
  format: Format
  untouched: boolean
}
/** A song kept in the library. */
export interface Song {
  key: string
  metadata: Metadata
  options: Options
  url: string
  note: string
  saved: { folder: string; name: string } | null
  updated: number
  bytes: number
}
/** A song in Spotify's folder. */
export interface LocalFile {
  /** Path inside the folder. */
  name: string
  metadata: Metadata
  duration: number
  bytes: number
  updated: number
  /** The library entry it was made from. */
  song: string | null
}
export interface Reopened {
  id: number
  audio: AudioDetails
  song: Song
  cover: string | null
}
export interface Folder {
  linked: boolean
  name: string | null
}
export interface ApiError {
  kind: 'bad_link' | 'attach' | 'network' | 'audio' | 'internal'
  message: string
}

/** False in a desktop browser, where the engine runs behind a local dev server. */
export const native = isTauri()

export function errorOf(e: unknown): ApiError {
  if (e && typeof e === 'object' && 'kind' in e && 'message' in e) return e as ApiError
  console.error(e)
  return { kind: 'internal', message: typeof e === 'string' ? e : 'Something went wrong. Try again.' }
}

async function http(cmd: string, body: BodyInit, headers: Record<string, string> = {}): Promise<Response> {
  const res = await fetch(`/api/${cmd}`, { method: 'POST', body, headers: { 'x-ez-dev': '1', ...headers } })
  if (!res.ok) {
    throw await res.json().catch(() => ({ kind: 'internal', message: 'The dev engine isn’t running. Use npm run dev:web.' }))
  }
  return res
}

async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  return native ? invoke<T>(cmd, args) : (await http(cmd, JSON.stringify(args))).json()
}

async function bytes(cmd: string, args: Record<string, unknown>): Promise<ArrayBuffer> {
  return native ? invoke<ArrayBuffer>(cmd, args) : (await http(cmd, JSON.stringify(args))).arrayBuffer()
}

async function upload<T>(cmd: string, file: File, id = 0): Promise<T> {
  const headers = { 'x-name': encodeURIComponent(file.name), 'x-id': String(id) }
  const data = new Uint8Array(await file.arrayBuffer())
  return native ? invoke<T>(cmd, data, { headers }) : (await http(cmd, data, headers)).json()
}

export const api = {
  identify: (url: string) => call<Link>('identify', { url }),
  expand: (text: string) => call<Expanded>('expand', { text }),
  openLink: (url: string) => call<Opened>('open_link', { url }),
  openFile: (file: File) => upload<[Opened, AudioDetails]>('open_file', file),
  attach: (id: number, file: File) => upload<AudioDetails>('attach', file, id),
  fetch: (id: number) => call<AudioDetails>('fetch', { id }),
  preview: (id: number) => bytes('preview', { id }),
  lookup: (title: string, artist: string, duration: number | null) =>
    call<{ metadata: Metadata; artwork: string | null } | null>('lookup', { title, artist, duration }),
  /** Square pictures from all over the web. */
  images: (query: string, page: number) => call<Cover[]>('images', { query, page }),
  albums: (query: string) => call<Cover[]>('albums', { query }),
  image: async (url: string) => new Blob([await bytes('image', { url })]),
  progress: (id: number) => call<number>('progress', { id }),
  convert: (id: number, job: Job) => call<Finished>('convert', { id, job }),
  close: (id: number) => call<null>('close', { id }),
  library: () => call<Song[]>('library'),
  keep: (id: number, song: Pick<Song, 'metadata' | 'options' | 'url' | 'note'> & { cover: string | null; thumb: string | null }) =>
    call<Song>('keep', { id, song }),
  reopen: (key: string) => call<Reopened>('reopen', { key }),
  thumb: (key: string) => bytes('thumb', { key }),
  forget: (key: string) => call<null>('forget', { key }),
  songPreview: (key: string) => bytes('song_preview', { key }),
  files: () => call<LocalFile[]>('files'),
  fileCover: (name: string) => bytes('file_cover', { name }),
  filePreview: (name: string) => bytes('file_preview', { name }),
  openFrom: (name: string) => call<[Opened, AudioDetails]>('open_from', { name }),
  deleteFile: (name: string) => call<null>('delete_file', { name }),
}

/** iOS features. Each has a sensible stand-in for the browser build. */
export const device = {
  /** Asks iOS whether the clipboard holds a link, without reading it or showing a prompt. */
  clipboardHasLink: () => (native ? invoke<boolean>('clipboard_has_link') : Promise.resolve(false)),
  clipboardRead: () => (native ? invoke<string | null>('clipboard_read') : navigator.clipboard.readText()),
  clipboardHasImage: () => (native ? invoke<boolean>('clipboard_has_image') : Promise.resolve(true)),
  async clipboardImage(): Promise<Blob | null> {
    if (native) {
      const data = await invoke<string | null>('clipboard_image')
      return data ? (await fetch(`data:image/jpeg;base64,${data}`)).blob() : null
    }
    for (const entry of await navigator.clipboard.read()) {
      const type = entry.types.find((t) => t.startsWith('image/'))
      if (type) return entry.getType(type)
    }
    return null
  },
  /** Shows a web page inside the app. Resolves when the user closes it. */
  browse: (url: string) => (native ? invoke<null>('browse', { url }) : Promise.resolve(void window.open(url))),
  /** Opens the Files picker once for all the given items. Resolves false if the user cancels. */
  async exportFiles(items: { id: number; filename: string }[]): Promise<boolean> {
    if (native) return invoke<boolean>('export_files', { ids: items.map((i) => i.id) })
    for (const { id, filename } of items) {
      const url = URL.createObjectURL(new Blob([await bytes('export_file', { id })]))
      Object.assign(document.createElement('a'), { href: url, download: filename }).click()
      setTimeout(() => URL.revokeObjectURL(url), 10_000)
    }
    return true
  },
  folder: () => call<Folder>('folder_status'),
  linkFolder: () => call<Folder>('link_folder'),
  unlinkFolder: () => call<Folder>('unlink_folder'),
  /** With `replace`, songs already in the folder are updated rather than added again. */
  saveToFolder: (ids: number[], replace: boolean) => call<null>('save_to_folder', { ids, replace }),
  /** Keeps the screen on, and asks iOS for extra time if the app is sent to the background. */
  working(on: boolean) {
    if (native) void invoke('working', { on }).catch(() => {})
  },
  openSpotify: () => (native ? invoke<null>('open_spotify') : Promise.resolve(null)),
  haptic(kind: 'tap' | 'select' | 'success' | 'error') {
    if (native) void invoke('haptic', { kind }).catch(() => {})
  },
}
