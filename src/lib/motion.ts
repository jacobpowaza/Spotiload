// Shared motion. Svelte runs these with the Web Animations API, which the reduced-motion rule in
// app.css doesn't reach, so each one checks the setting itself.
import { flip } from 'svelte/animate'
import { quintOut } from 'svelte/easing'
import { fade, fly, slide, type TransitionConfig } from 'svelte/transition'

export const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches
const ms = (duration: number) => (still() ? 0 : duration)

/** A full screen that comes up from the bottom edge and leaves the same way. */
export const screen = (_: Element): TransitionConfig => ({
  duration: ms(380),
  easing: quintOut,
  css: (_t, u) => `transform: translateY(${u * 100}%)`,
})

/** A bottom sheet. `from` is how far it has been dragged, so it leaves from under the finger. */
export function sheet(_: Element, from: () => number = () => 0): TransitionConfig {
  const drag = from()
  return { duration: ms(360), easing: quintOut, css: (t, u) => `transform: translateY(calc(${u * 100}% + ${drag * t}px))` }
}

export const scrim = (node: Element) => fade(node, { duration: ms(240) })

/** Small things that float in, such as messages and bars. */
export const rise = (node: Element) => fly(node, { y: 16, duration: ms(260), easing: quintOut })

/** Opens or closes the space something takes. With `when` false it goes at once. */
export const collapse = (node: Element, { when = true }: { when?: boolean } = {}) =>
  slide(node, { duration: when ? ms(280) : 0, easing: quintOut })

/** Rows moving to their new places after sorting, searching or removing. */
export const reorder = (node: Element, rects: { from: DOMRect; to: DOMRect }) =>
  flip(node, rects, { duration: ms(320), easing: quintOut })
