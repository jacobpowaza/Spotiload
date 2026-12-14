// Shared motion. Svelte runs these with the Web Animations API, which the reduced-motion rule in
// app.css doesn't reach, so each one checks the setting itself.
import { flip } from 'svelte/animate'
import { quintOut } from 'svelte/easing'
import { fade, fly, slide, type TransitionConfig } from 'svelte/transition'

export const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches
const ms = (duration: number) => (still() ? 0 : duration)

/** Up from the bottom edge and back. `from` is how far it has been dragged, so it leaves from under the finger. */
function up(duration: number, from: () => number = () => 0): TransitionConfig {
  const drag = from()
  return { duration: ms(duration), easing: quintOut, css: (t, u) => `transform: translateY(calc(${u * 100}% + ${drag * t}px))` }
}

/** A full screen. */
export const screen = (_: Element, from?: () => number) => up(380, from)
/** A bottom sheet. */
export const sheet = (_: Element, from?: () => number) => up(360, from)

export const scrim = (node: Element) => fade(node, { duration: ms(240) })

/** Small things that float in, such as messages and bars. */
export const rise = (node: Element) => fly(node, { y: 16, duration: ms(260), easing: quintOut })

/** Opens or closes the space something takes. With `when` false it goes at once. */
export const collapse = (node: Element, { when = true }: { when?: boolean } = {}) =>
  slide(node, { duration: when ? ms(280) : 0, easing: quintOut })

/** Rows moving to their new places after sorting, searching or removing. */
export const reorder = (node: Element, rects: { from: DOMRect; to: DOMRect }) =>
  flip(node, rects, { duration: ms(320), easing: quintOut })
