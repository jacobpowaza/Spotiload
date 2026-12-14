const MAX = 1200

export interface Artwork {
  /** JPEG `data:` URL, shown in the app and embedded in the file. */
  url: string
  /** Small copy for lists and the library grid. */
  thumb: string
  /** Darkened dominant colour, as `r g b`. */
  tint: string
}

type Render = (size: number) => { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D }

/** Draws a picture as a centred square, at whatever sizes `use` asks for. */
async function square<T>(blob: Blob, use: (render: Render, side: number) => T): Promise<Awaited<T>> {
  const src = URL.createObjectURL(blob)
  try {
    const img = new Image()
    img.src = src
    await img.decode()
    const side = Math.min(img.naturalWidth, img.naturalHeight)
    if (!side) throw new Error('empty image')
    return await use((size) => {
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = size
      const ctx = canvas.getContext('2d', { willReadFrequently: size < 100 })!
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, size, size)
      ctx.imageSmoothingQuality = 'high'
      ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, size, size)
      return { canvas, ctx }
    }, side)
  } finally {
    URL.revokeObjectURL(src)
  }
}

/** Crops to a square JPEG, the shape and format every player handles. */
export const makeArtwork = (blob: Blob) =>
  square(blob, (render, side): Artwork => ({
    url: render(Math.min(side, MAX)).canvas.toDataURL('image/jpeg', 0.9),
    thumb: render(Math.min(side, 360)).canvas.toDataURL('image/jpeg', 0.82),
    tint: tint(render(24).ctx.getImageData(0, 0, 24, 24).data),
  }))

/** A small copy for lists. */
export const thumbnail = (blob: Blob) =>
  square(blob, (render, side) => new Promise<Blob>((done, fail) =>
    render(Math.min(side, 240)).canvas.toBlob((b) => (b ? done(b) : fail(new Error('empty image'))), 'image/jpeg', 0.82)))

/** Average colour weighted towards saturated pixels, dimmed so white text stays readable on it. */
function tint(px: Uint8ClampedArray): string {
  let r = 0, g = 0, b = 0, total = 0
  for (let i = 0; i < px.length; i += 4) {
    const [pr, pg, pb] = [px[i]!, px[i + 1]!, px[i + 2]!]
    const max = Math.max(pr, pg, pb)
    const weight = 0.05 + (max ? (max - Math.min(pr, pg, pb)) / max : 0) * (max / 255)
    r += pr * weight
    g += pg * weight
    b += pb * weight
    total += weight
  }
  const luma = (0.2126 * r + 0.7152 * g + 0.0722 * b) / total
  const k = Math.min(1, 80 / Math.max(luma, 1)) / total
  return [r * k, g * k, b * k].map(Math.round).join(' ')
}
