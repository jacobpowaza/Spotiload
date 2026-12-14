import type { AudioDetails, Format } from './api'

export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds))
  const [h, m, r] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60), String(s % 60).padStart(2, '0')]
  return h ? `${h}:${String(m).padStart(2, '0')}:${r}` : `${m}:${r}`
}

export const megabytes = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`

/** What the user picks. "original" keeps the source's own format. */
export type Choice = Format | 'original'

export const FORMATS: { id: Format; label: string; hint: string }[] = [
  { id: 'mp3', label: 'MP3', hint: 'Works best with Spotify' },
  { id: 'm4a', label: 'M4A', hint: 'Small files that sound great' },
  { id: 'flac', label: 'FLAC', hint: 'Lossless, larger files' },
  { id: 'wav', label: 'WAV', hint: 'Uncompressed, the largest files' },
]

export const resolve = (choice: Choice, a: AudioDetails | null): Format => (choice === 'original' ? (a?.format ?? 'mp3') : choice)

export function qualities(choice: Choice): { value: number | null; label: string }[] {
  if (choice === 'original') return []
  const best = { value: null, label: 'Best' }
  if (choice === 'mp3' || choice === 'm4a') {
    return [best, ...[256, 192, 128].map((value) => ({ value, label: `${value}` }))]
  }
  return [best, { value: 24, label: '24-bit' }, { value: 16, label: '16-bit' }]
}

/** Short form for a settings row, such as "MP3, 192 kbps". */
export function summary(choice: Choice, quality: number | null): string {
  if (choice === 'original') return 'Original'
  const unit = choice === 'mp3' || choice === 'm4a' ? ' kbps' : '-bit'
  return `${choice.toUpperCase()}${quality ? `, ${quality}${unit}` : ''}`
}

export const codec = (a: AudioDetails) => `${a.codec}${a.kbps ? ` ${a.kbps} kbps` : ''}`

/** One line on what the current choice will do. */
export function outcome(a: AudioDetails | null, choice: Choice, quality: number | null, normalize: boolean, trimmed: boolean): string {
  const format = resolve(choice, a)
  const lossy = format === 'mp3' || format === 'm4a'
  const copies = quality === null && !normalize && !!a && a.format === format && (!trimmed || a.codec === 'AAC')
  let effect: string
  if (copies) effect = 'Keeps the original audio untouched.'
  else if (lossy) effect = `Converts to ${quality ?? (format === 'mp3' ? 320 : 256)} kbps.`
  else effect = a && !a.lossless ? `Larger file. The source is ${a.codec}, so it won’t sound better.` : 'Lossless.'
  return format === 'mp3' ? effect : `${effect} Spotify on iPhone may not show ${format.toUpperCase()} files.`
}
