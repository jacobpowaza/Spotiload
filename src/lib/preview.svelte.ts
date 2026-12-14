import { api } from './api'
import type { Row } from './library.svelte'

/** Plays songs straight from the library, one at a time. */
class Preview {
  row = $state.raw<Row | null>(null)
  playing = $state(false)
  loading = $state(false)
  progress = $state(0)
  error = $state('')
  #audio = new Audio()

  constructor() {
    const a = this.#audio
    a.onplay = () => (this.playing = true)
    a.onpause = () => (this.playing = false)
    a.ontimeupdate = () => (this.progress = a.duration ? a.currentTime / a.duration : 0)
  }

  async toggle(row: Row) {
    this.error = ''
    if (this.row?.id === row.id && this.row.updated === row.updated && this.#audio.src) {
      if (this.playing) this.#audio.pause()
      else await this.#audio.play().catch(() => {})
      return
    }
    this.stop()
    // iOS only lets audio start later if it was touched during the tap itself.
    this.#audio.load()
    this.row = row
    this.loading = true
    try {
      const data = await (row.file ? api.filePreview(row.file.name) : api.songPreview(row.song!.key))
      if (this.row !== row) return
      this.#audio.src = URL.createObjectURL(new Blob([data], { type: sniff(data) }))
      await this.#audio.play()
    } catch (e) {
      if (this.row !== row) return
      console.error(e)
      this.stop()
      this.error = `“${row.title}” can’t be played.`
    } finally {
      if (this.row === row) this.loading = false
    }
  }

  stop() {
    const src = this.#audio.src
    this.#audio.pause()
    this.#audio.removeAttribute('src')
    if (src) URL.revokeObjectURL(src)
    Object.assign(this, { row: null, loading: false, progress: 0 })
  }
}

/** The engine sends MP3, WAV, FLAC or M4A, whatever the song's own format. */
function sniff(data: ArrayBuffer): string {
  const head = String.fromCharCode(...new Uint8Array(data.slice(0, 8)))
  if (head.startsWith('RIFF')) return 'audio/wav'
  if (head.startsWith('fLaC')) return 'audio/flac'
  return head.slice(4) === 'ftyp' ? 'audio/mp4' : 'audio/mpeg'
}

export const preview = new Preview()
