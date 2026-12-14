// Swiping down to dismiss, from anywhere on a sheet or screen, as iOS does.

export interface Swipe {
  /** How far down the finger has dragged; 0 when it lets go without dismissing. */
  move: (distance: number) => void
  dismiss: () => void
  /** Far enough to dismiss without a flick. */
  threshold: number
}

/** Places where dragging means something else. */
const OWN = 'input:not([type=file]):not([type=checkbox]), textarea, [role=slider], [data-noswipe]'
/** Movement before we decide what the finger is doing. */
const SLOP = 8

export function swipeDown({ move, dismiss, threshold }: Swipe) {
  return (node: HTMLElement) => {
    let start: { x: number; y: number } | null = null
    let dragging = false
    let distance = 0
    let last = { y: 0, at: 0 }
    /** Pixels per millisecond, downwards. */
    let speed = 0

    /** Whether something under the finger still has to scroll back before the swipe can move us. */
    function scrolled(from: Element) {
      // A header or grab handle always drags.
      if (from.closest('[data-handle]')) return false
      for (let el: Element | null = from; el && el !== node; el = el.parentElement) if (el.scrollTop > 0) return true
      return false
    }

    function begin(target: EventTarget | null, x: number, y: number, at: number) {
      start = null
      dragging = false
      if (!(target instanceof Element)) return
      // A sheet opened from a screen sits inside it in the page, but is its own surface.
      const dialog = target.closest('dialog')
      if ((dialog && dialog !== node) || target.closest(OWN) || scrolled(target)) return
      start = { x, y }
      last = { y, at }
      distance = speed = 0
    }

    function drag(x: number, y: number, at: number, event: Event) {
      if (!start) return
      const dx = x - start.x
      const dy = y - start.y
      const downwards = dy > 0 && dy >= Math.abs(dx)
      if (!dragging) {
        // Claimed from the first movement, or iOS starts a scroll that can't be taken back.
        if (downwards && event.cancelable) event.preventDefault()
        if (Math.hypot(dx, dy) < SLOP) return
        if (!downwards) return void (start = null)
        dragging = true
      }
      if (event.cancelable) event.preventDefault()
      if (at > last.at) speed = (y - last.y) / (at - last.at)
      last = { y, at }
      distance = Math.max(0, dy - SLOP)
      move(distance)
    }

    function finish(at: number, cancelled = false) {
      const was = dragging
      start = null
      dragging = false
      if (!was) return
      // A short flick counts too, unless the finger rested before lifting.
      if (!cancelled && (distance > threshold || (distance > 24 && speed > 0.5 && at - last.at < 80))) dismiss()
      else move(0)
    }

    const touchstart = (e: TouchEvent) => {
      const t = e.touches[0]!
      if (e.touches.length > 1) return finish(e.timeStamp, true)
      begin(e.target, t.clientX, t.clientY, e.timeStamp)
    }
    const touchmove = (e: TouchEvent) => drag(e.touches[0]!.clientX, e.touches[0]!.clientY, e.timeStamp, e)
    const touchend = (e: TouchEvent) => {
      // A drag must not also press whatever it started on.
      if (dragging && e.cancelable) e.preventDefault()
      finish(e.timeStamp)
    }
    const touchcancel = (e: TouchEvent) => finish(e.timeStamp, true)

    // The same with a mouse, for the desktop browser build.
    const mousemove = (e: MouseEvent) => drag(e.clientX, e.clientY, e.timeStamp, e)
    const mouseup = (e: MouseEvent) => {
      removeEventListener('mousemove', mousemove)
      removeEventListener('mouseup', mouseup)
      if (dragging) {
        const swallow = (click: Event) => click.stopPropagation()
        addEventListener('click', swallow, { capture: true, once: true })
        setTimeout(() => removeEventListener('click', swallow, { capture: true }))
      }
      finish(e.timeStamp)
    }
    const pointerdown = (e: PointerEvent) => {
      if (e.pointerType !== 'mouse' || e.button !== 0) return
      begin(e.target, e.clientX, e.clientY, e.timeStamp)
      addEventListener('mousemove', mousemove)
      addEventListener('mouseup', mouseup)
    }

    node.addEventListener('touchstart', touchstart, { passive: true })
    node.addEventListener('touchmove', touchmove, { passive: false })
    node.addEventListener('touchend', touchend)
    node.addEventListener('touchcancel', touchcancel)
    node.addEventListener('pointerdown', pointerdown)
    return () => {
      node.removeEventListener('touchstart', touchstart)
      node.removeEventListener('touchmove', touchmove)
      node.removeEventListener('touchend', touchend)
      node.removeEventListener('touchcancel', touchcancel)
      node.removeEventListener('pointerdown', pointerdown)
      removeEventListener('mousemove', mousemove)
      removeEventListener('mouseup', mouseup)
    }
  }
}
