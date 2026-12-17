import {
  type HTMLAttributes,
  type ReactNode,
  type Ref,
  type RefObject,
  useLayoutEffect,
  useRef,
} from "react"

import { cn } from "@/lib/utils"
import {
  computeThumbGeometry,
  easedScrollTop,
  isScrollbarActive,
  overlayHideDelay,
  PAGE_DURATION_MS,
  pageScrollTarget,
  resolveBarVisibility,
  resolveScrollLane,
  type ScrollbarMode,
  type ScrollLaneState,
  scrollbarModeFromProbe,
  scrollTopForThumbOffset,
  stepThumbLength,
  THUMB_END_INSET_PX,
} from "@/utils/overlay-scrollbar"

const ticks = new Set<() => boolean>()
let frame = 0
let frameDirty = false

function wakeScrollTicks() {
  frameDirty = true
  if (frame !== 0) return
  frame = requestAnimationFrame(runScrollTicks)
}

function runScrollTicks() {
  frameDirty = false
  let moving = false
  for (const tick of ticks) {
    if (tick()) moving = true
  }
  frame = moving || frameDirty ? requestAnimationFrame(runScrollTicks) : 0
}

function registerScrollTick(tick: () => boolean) {
  ticks.add(tick)
  wakeScrollTicks()
  return () => {
    ticks.delete(tick)
  }
}

type ModeListener = (mode: ScrollbarMode) => void

let probe: HTMLDivElement | null = null
let scrollbarMode: ScrollbarMode = "when-scrolling"
const modeListeners = new Set<ModeListener>()
let modeListening = false

function ensureProbe(): HTMLDivElement {
  if (probe) return probe
  const node = document.createElement("div")
  node.className = "dw-scrollbar-probe"
  node.setAttribute("aria-hidden", "true")
  const inner = document.createElement("div")
  node.append(inner)
  document.body.append(node)
  probe = node
  return node
}

function readScrollbarMode(): ScrollbarMode {
  const node = ensureProbe()
  return scrollbarModeFromProbe(node.offsetWidth, node.clientWidth)
}

function publishScrollbarMode() {
  const next = readScrollbarMode()
  if (next === scrollbarMode) return
  scrollbarMode = next
  for (const listener of modeListeners) listener(next)
}

function ensureModeListening() {
  if (modeListening) return
  modeListening = true
  window.addEventListener("resize", publishScrollbarMode)
  window.addEventListener("focus", publishScrollbarMode)
}

function subscribeScrollbarMode(listener: ModeListener) {
  ensureModeListening()
  scrollbarMode = readScrollbarMode()
  listener(scrollbarMode)
  modeListeners.add(listener)
  return () => {
    modeListeners.delete(listener)
  }
}

function assignRef<T>(ref: Ref<T> | undefined, value: T | null) {
  if (typeof ref === "function") ref(value)
  else if (ref) ref.current = value
}

function prefersReducedMotion() {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches
}

interface ScrollAreaProps extends HTMLAttributes<HTMLElement> {
  as?: "div" | "main"
  variant?: "default" | "menu"
  children?: ReactNode
  ref?: Ref<HTMLElement>
}

function ScrollArea({
  as = "div",
  variant = "default",
  className,
  children,
  ref,
  ...rest
}: ScrollAreaProps) {
  const viewportRef = useRef<HTMLElement | null>(null)
  const setRef = (node: HTMLElement | null) => {
    viewportRef.current = node
    assignRef(ref, node)
  }
  const classes = cn("dw-scroll-host", variant === "menu" && "is-menu", className)
  const overlay = <ScrollAreaOverlay viewportRef={viewportRef} />

  if (as === "main") {
    return (
      <main className={classes}>
        <div {...rest} ref={setRef} className="dw-scroll-viewport">
          {children}
        </div>
        {overlay}
      </main>
    )
  }

  return (
    <div className={classes}>
      <div {...rest} ref={setRef} className="dw-scroll-viewport">
        {children}
      </div>
      {overlay}
    </div>
  )
}

function ScrollAreaOverlay({ viewportRef }: { viewportRef: RefObject<HTMLElement | null> }) {
  const barRef = useRef<HTMLDivElement>(null)
  const hitRef = useRef<HTMLDivElement>(null)
  const thumbRef = useRef<HTMLDivElement>(null)

  useLayoutEffect(() => {
    const bar = barRef.current
    const hit = hitRef.current
    const thumb = thumbRef.current
    const viewport = viewportRef.current
    const host = viewport?.parentElement ?? null
    if (!bar || !hit || !thumb || !viewport || !host) return

    let renderedLength = -1
    let lastScrollTop = viewport.scrollTop
    let lastNow = 0
    let hideAt: number | null = null
    let hovering = false
    let dragging = false
    let grabOffset = 0
    let mode: ScrollbarMode = scrollbarMode
    let reducedMotion = prefersReducedMotion()
    let writtenScrollTop: number | null = null
    let pageAnim: { from: number; to: number; start: number } | null = null
    let hideTimer = 0
    let lane: ScrollLaneState = {
      laneActive: host.dataset.scrollable === "true",
      suppressed: false,
      released: false,
    }

    const motionMedia = window.matchMedia("(prefers-reduced-motion: reduce)")

    let idleCheck = false

    const armHideTimer = () => {
      window.clearTimeout(hideTimer)
      const delay = overlayHideDelay(reducedMotion)
      // A zero delay still needs one follow-up frame after scrolling stops.
      // Hover and drag stay visible until they end, so they must not spin a 0ms timer.
      const followScrollOnly = delay === 0 && (hovering || dragging)
      if (mode === "always" || followScrollOnly) {
        hideTimer = 0
        return
      }
      hideTimer = window.setTimeout(() => {
        hideTimer = 0
        idleCheck = true
        wakeScrollTicks()
      }, delay)
    }

    const writeScrollTop = (value: number) => {
      writtenScrollTop = value
      viewport.scrollTop = value
    }

    const tick = () => {
      const now = performance.now()
      if (pageAnim) {
        const elapsed = now - pageAnim.start
        const nextTop = easedScrollTop(
          pageAnim.from,
          pageAnim.to,
          elapsed,
          PAGE_DURATION_MS,
          reducedMotion,
        )
        writeScrollTop(nextTop)
        if (reducedMotion || elapsed >= PAGE_DURATION_MS) pageAnim = null
      }

      const scrollTop = viewport.scrollTop
      const scrollHeight = viewport.scrollHeight
      const clientHeight = viewport.clientHeight
      const geometry = computeThumbGeometry({
        scrollTop,
        scrollHeight,
        clientHeight,
        trackHeight: clientHeight,
      })
      const dt = lastNow > 0 ? (now - lastNow) / 1000 : 0
      lastNow = now
      if (renderedLength < 0 || reducedMotion) renderedLength = geometry.length
      else renderedLength = stepThumbLength(renderedLength, geometry.length, dt, false)

      const maxOffset = Math.max(0, geometry.usable - renderedLength)
      const maxScroll = scrollHeight - clientHeight
      const offset =
        geometry.hidden || maxScroll <= 0 || maxOffset <= 0
          ? 0
          : clampUnit(scrollTop / maxScroll) * maxOffset

      lane = resolveScrollLane(lane, scrollHeight, clientHeight)
      if (lane.laneActive) host.dataset.scrollable = "true"
      else delete host.dataset.scrollable
      const overflowing = lane.laneActive && clientHeight > 0
      thumb.style.height = `${renderedLength}px`
      thumb.style.transform = `translate3d(0, ${THUMB_END_INSET_PX + offset}px, 0)`

      const scrollMoved = scrollTop !== lastScrollTop
      lastScrollTop = scrollTop
      const interacting = isScrollbarActive({ hovering, dragging, scrollMoved })
      let visibility = resolveBarVisibility({
        mode,
        interacting,
        reducedMotion,
        now,
        hideAt,
      })
      if (idleCheck && !interacting) {
        visibility = { visible: false, hideAt: null }
      }
      idleCheck = false
      hideAt = visibility.hideAt
      if (interacting) armHideTimer()

      host.classList.toggle("is-overflowing", overflowing)
      host.classList.toggle("is-bar-visible", overflowing && visibility.visible)
      host.dataset.scrollbar = mode

      const lengthSettled = Math.abs(renderedLength - geometry.length) < 0.1
      return pageAnim !== null || !lengthSettled
    }

    const onScroll = () => {
      if (writtenScrollTop !== null && Math.abs(viewport.scrollTop - writtenScrollTop) <= 1) {
        writtenScrollTop = null
        wakeScrollTicks()
        return
      }
      writtenScrollTop = null
      pageAnim = null
      wakeScrollTicks()
    }

    const onPointerDown = (event: PointerEvent) => {
      if (event.button !== 0 || host.classList.contains("is-overflowing") === false) return
      const thumbRect = thumb.getBoundingClientRect()
      const y = event.clientY
      pageAnim = null
      if (thumbRect.height > 0 && y >= thumbRect.top && y <= thumbRect.bottom) {
        dragging = true
        grabOffset = y - thumbRect.top
        host.classList.add("is-dragging")
        try {
          hit.setPointerCapture(event.pointerId)
        } catch {
          // Untrusted pointer events cannot capture; later moves still update while delivered.
        }
      } else {
        const direction: -1 | 1 = y < thumbRect.top ? -1 : 1
        const target = pageScrollTarget({
          scrollTop: viewport.scrollTop,
          clientHeight: viewport.clientHeight,
          scrollHeight: viewport.scrollHeight,
          direction,
        })
        if (reducedMotion) {
          writeScrollTop(target)
        } else {
          pageAnim = { from: viewport.scrollTop, to: target, start: performance.now() }
        }
      }
      event.preventDefault()
      event.stopPropagation()
      wakeScrollTicks()
    }

    const onPointerMove = (event: PointerEvent) => {
      if (!dragging) return
      const rect = viewport.getBoundingClientRect()
      const usable = Math.max(0, viewport.clientHeight - THUMB_END_INSET_PX * 2)
      const thumbOffset = event.clientY - rect.top - THUMB_END_INSET_PX - grabOffset
      const nextTop = scrollTopForThumbOffset({
        thumbOffset,
        thumbLength: renderedLength,
        usable,
        scrollHeight: viewport.scrollHeight,
        clientHeight: viewport.clientHeight,
      })
      writeScrollTop(nextTop)
      wakeScrollTicks()
    }

    const endDrag = (event: PointerEvent) => {
      if (!dragging) return
      dragging = false
      host.classList.remove("is-dragging")
      if (hit.hasPointerCapture(event.pointerId)) hit.releasePointerCapture(event.pointerId)
      const bounds = hit.getBoundingClientRect()
      const inside =
        event.clientX >= bounds.left &&
        event.clientX <= bounds.right &&
        event.clientY >= bounds.top &&
        event.clientY <= bounds.bottom
      if (!inside) {
        hovering = false
        host.classList.remove("is-hot")
      }
      wakeScrollTicks()
    }

    const onPointerEnter = () => {
      hovering = true
      host.classList.add("is-hot")
      wakeScrollTicks()
    }
    const onPointerLeave = () => {
      if (dragging) return
      hovering = false
      host.classList.remove("is-hot")
      wakeScrollTicks()
    }

    const controller = new AbortController()
    const { signal } = controller
    viewport.addEventListener("scroll", onScroll, { passive: true, signal })
    hit.addEventListener("pointerdown", onPointerDown, { signal })
    hit.addEventListener("pointermove", onPointerMove, { signal })
    hit.addEventListener("pointerup", endDrag, { signal })
    hit.addEventListener("pointercancel", endDrag, { signal })
    hit.addEventListener("pointerenter", onPointerEnter, { signal })
    hit.addEventListener("pointerleave", onPointerLeave, { signal })

    const onMotionChange = () => {
      reducedMotion = motionMedia.matches
      wakeScrollTicks()
    }
    motionMedia.addEventListener("change", onMotionChange)

    const resizeObserver = new ResizeObserver(() => wakeScrollTicks())
    resizeObserver.observe(viewport)
    const observeContent = () => {
      for (const child of viewport.children) {
        if (child !== bar) resizeObserver.observe(child)
      }
    }
    observeContent()
    const mutationObserver = new MutationObserver(() => {
      observeContent()
      wakeScrollTicks()
    })
    mutationObserver.observe(viewport, { childList: true })

    const unsubscribeMode = subscribeScrollbarMode((next) => {
      mode = next
      host.dataset.scrollbar = next
      wakeScrollTicks()
    })
    const unregister = registerScrollTick(tick)

    return () => {
      window.clearTimeout(hideTimer)
      controller.abort()
      motionMedia.removeEventListener("change", onMotionChange)
      resizeObserver.disconnect()
      mutationObserver.disconnect()
      unsubscribeMode()
      unregister()
      host.classList.remove("is-overflowing", "is-bar-visible", "is-hot", "is-dragging")
      delete host.dataset.scrollbar
      delete host.dataset.scrollable
    }
  }, [viewportRef])

  return (
    <div ref={barRef} className="dw-scroll-bar" aria-hidden="true">
      <div ref={hitRef} className="dw-scroll-hit">
        <div className="dw-scroll-track" />
        <div ref={thumbRef} className="dw-scroll-thumb" />
      </div>
    </div>
  )
}

function clampUnit(value: number) {
  if (value < 0) return 0
  if (value > 1) return 1
  return value
}

export { ScrollArea }
