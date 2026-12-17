/** Pure geometry and visibility rules for the overlay scrollbar. */

export const THUMB_MAX_RATIO = 0.4
export const THUMB_MIN_PX = 32
export const THUMB_END_INSET_PX = 3
export const HIT_ZONE_PX = 12
export const MENU_HIT_ZONE_PX = 10
export const PAGE_FRACTION = 0.9
export const PAGE_DURATION_MS = 260
export const HIDE_DELAY_MS = 800
export const THUMB_EASE_RATE = 14
/** Ignore a subpixel surplus so a resting menu does not grow a lane. */
export const SCROLL_LANE_ON_PX = 1
/**
 * After a lane toggle fails to settle (text wrapping at the boundary),
 * stay without a lane until the content overflows by a full line.
 */
export const SCROLL_LANE_REARM_PX = 24

export interface ScrollLaneState {
  /** Reserve the right lane and draw the overlay bar. */
  laneActive: boolean
  /** A wrap-boundary flip was detected; ignore tiny overflow until rearm. */
  suppressed: boolean
  /** The lane was removed on the previous decision. */
  released: boolean
}

export type ScrollbarMode = "always" | "when-scrolling"

export interface ThumbGeometry {
  /** Thumb length in px, already capped and floored. */
  length: number
  /** Distance from the start of the usable track to the thumb. */
  offset: number
  /** Track length between the end insets. */
  usable: number
  endInset: number
  /** True when the content fits, so no thumb should be drawn. */
  hidden: boolean
}

export function clamp(value: number, min: number, max: number): number {
  if (max < min) return min
  return Math.min(max, Math.max(min, value))
}

/**
 * Classic scrollbars take layout width (`offsetWidth - clientWidth > 0`).
 * Overlay scrollbars ("When scrolling", or "Automatically" with a trackpad) do not.
 */
export function scrollbarModeFromProbe(offsetWidth: number, clientWidth: number): ScrollbarMode {
  return offsetWidth - clientWidth > 0 ? "always" : "when-scrolling"
}

/**
 * Thumb length is the visible share of the track, capped at 40% so a barely
 * overflowing pane does not draw a heavy block, and at least 32px when the
 * track is tall enough. The floor never exceeds the cap or the usable track,
 * so short menus stay thin instead of filling the lane.
 */
export function computeThumbLength(
  viewRatio: number,
  trackHeight: number,
  endInset = THUMB_END_INSET_PX,
): number {
  const usable = Math.max(0, trackHeight - endInset * 2)
  if (usable <= 0 || trackHeight <= 0) return 0
  const natural = clamp(viewRatio, 0, 1) * trackHeight
  const maxLength = Math.min(usable, trackHeight * THUMB_MAX_RATIO)
  const minLength = Math.min(THUMB_MIN_PX, maxLength)
  return clamp(natural, minLength, maxLength)
}

export function computeThumbGeometry(input: {
  scrollTop: number
  scrollHeight: number
  clientHeight: number
  trackHeight: number
  endInset?: number
}): ThumbGeometry {
  const endInset = input.endInset ?? THUMB_END_INSET_PX
  const trackHeight = Math.max(0, input.trackHeight)
  const usable = Math.max(0, trackHeight - endInset * 2)
  const maxScroll = input.scrollHeight - input.clientHeight
  if (usable <= 0 || input.clientHeight <= 0 || input.scrollHeight <= 0 || maxScroll <= 0) {
    return { length: 0, offset: 0, usable, endInset, hidden: true }
  }

  const viewRatio = input.clientHeight / input.scrollHeight
  const length = computeThumbLength(viewRatio, trackHeight, endInset)
  const maxOffset = Math.max(0, usable - length)
  const offset = maxOffset * clamp(input.scrollTop / maxScroll, 0, 1)
  return { length, offset, usable, endInset, hidden: length <= 0 }
}

/** Map a thumb offset back to a scroll offset. Dragging uses this 1:1. */
export function scrollTopForThumbOffset(input: {
  thumbOffset: number
  thumbLength: number
  usable: number
  scrollHeight: number
  clientHeight: number
}): number {
  const maxScroll = input.scrollHeight - input.clientHeight
  const maxOffset = input.usable - input.thumbLength
  if (maxScroll <= 0 || maxOffset <= 0) return 0
  return clamp(input.thumbOffset / maxOffset, 0, 1) * maxScroll
}

/** Track clicks page by 90% of the view, clamped to the scroll range. */
export function pageScrollTarget(input: {
  scrollTop: number
  clientHeight: number
  scrollHeight: number
  direction: -1 | 1
  fraction?: number
}): number {
  const maxScroll = Math.max(0, input.scrollHeight - input.clientHeight)
  const delta = input.clientHeight * (input.fraction ?? PAGE_FRACTION) * input.direction
  return clamp(input.scrollTop + delta, 0, maxScroll)
}

export function easeOutCubic(amount: number): number {
  const t = clamp(amount, 0, 1)
  return 1 - (1 - t) ** 3
}

export function easedScrollTop(
  from: number,
  to: number,
  elapsedMs: number,
  durationMs = PAGE_DURATION_MS,
  reducedMotion = false,
): number {
  if (reducedMotion || durationMs <= 0 || elapsedMs >= durationMs) return to
  if (elapsedMs <= 0) return from
  return from + (to - from) * easeOutCubic(elapsedMs / durationMs)
}

/**
 * Length eases when content or the track changes.
 * `len += (target - len) * (1 - e^(-14 dt))`. Scrolling does not change `target`.
 */
export function stepThumbLength(
  current: number,
  target: number,
  dtSeconds: number,
  reducedMotion = false,
): number {
  if (reducedMotion) return target
  if (!(dtSeconds > 0)) return current
  const next = current + (target - current) * (1 - Math.exp(-THUMB_EASE_RATE * dtSeconds))
  if (Math.abs(target - next) < 0.1) return target
  return next
}

export function isScrollbarActive(input: {
  hovering: boolean
  dragging: boolean
  scrollMoved: boolean
}): boolean {
  return input.hovering || input.dragging || input.scrollMoved
}

export interface BarVisibility {
  visible: boolean
  /** Absolute time to hide, or null when idle or always shown. */
  hideAt: number | null
}

/**
 * "Always" keeps the bar shown.
 * "When scrolling" shows while the pointer, drag, or scroll position is active,
 * then hides `HIDE_DELAY_MS` after the last activity. Reduced motion hides
 * immediately once activity stops (no fade delay).
 */
export function resolveBarVisibility(input: {
  mode: ScrollbarMode
  interacting: boolean
  reducedMotion: boolean
  now: number
  hideAt: number | null
}): BarVisibility {
  if (input.mode === "always") return { visible: true, hideAt: null }
  if (input.interacting) {
    if (input.reducedMotion) return { visible: true, hideAt: null }
    return { visible: true, hideAt: input.now + HIDE_DELAY_MS }
  }
  if (input.reducedMotion) return { visible: false, hideAt: null }
  if (input.hideAt !== null && input.now < input.hideAt) {
    return { visible: true, hideAt: input.hideAt }
  }
  return { visible: false, hideAt: null }
}

export function overlayHideDelay(reducedMotion: boolean): number {
  return reducedMotion ? 0 : HIDE_DELAY_MS
}

export function initialScrollLaneState(): ScrollLaneState {
  return { laneActive: false, suppressed: false, released: false }
}

/**
 * Turn the scrollbar lane on only while the content overflows vertically.
 * Padding for that lane can reflow text and change the overflow by a pixel
 * or a line, which would otherwise toggle the lane on every resize. A turn
 * off that is immediately contradicted freezes the lane off until the
 * overflow is clearly larger than that boundary.
 */
export function resolveScrollLane(
  state: ScrollLaneState,
  scrollHeight: number,
  clientHeight: number,
): ScrollLaneState {
  if (clientHeight <= 0) {
    return { laneActive: false, suppressed: state.suppressed, released: false }
  }
  const overflow = scrollHeight - clientHeight

  if (state.suppressed) {
    if (overflow > SCROLL_LANE_REARM_PX) {
      return { laneActive: true, suppressed: false, released: false }
    }
    return { laneActive: false, suppressed: true, released: false }
  }

  const overflows = overflow > SCROLL_LANE_ON_PX
  if (!state.laneActive && overflows && state.released) {
    return { laneActive: false, suppressed: true, released: false }
  }
  if (state.laneActive && !overflows) {
    return { laneActive: false, suppressed: false, released: true }
  }
  return { laneActive: overflows, suppressed: false, released: false }
}
