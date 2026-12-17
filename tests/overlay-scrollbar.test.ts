import assert from "node:assert/strict"
import test from "node:test"
import {
  computeThumbGeometry,
  computeThumbLength,
  easedScrollTop,
  HIDE_DELAY_MS,
  initialScrollLaneState,
  isScrollbarActive,
  overlayHideDelay,
  PAGE_DURATION_MS,
  PAGE_FRACTION,
  pageScrollTarget,
  resolveBarVisibility,
  resolveScrollLane,
  SCROLL_LANE_ON_PX,
  SCROLL_LANE_REARM_PX,
  scrollbarModeFromProbe,
  scrollTopForThumbOffset,
  stepThumbLength,
  THUMB_EASE_RATE,
  THUMB_END_INSET_PX,
  THUMB_MAX_RATIO,
  THUMB_MIN_PX,
} from "../src/utils/overlay-scrollbar.ts"

test("caps a barely overflowing thumb at 40% of the track", () => {
  const trackHeight = 500
  const geometry = computeThumbGeometry({
    scrollTop: 0,
    scrollHeight: 520,
    clientHeight: 500,
    trackHeight,
  })

  assert.equal(geometry.hidden, false)
  assert.ok(geometry.length <= trackHeight * THUMB_MAX_RATIO + 1e-6)
  assert.ok(Math.abs(geometry.length - trackHeight * THUMB_MAX_RATIO) < 1e-6)
  assert.ok(geometry.length < trackHeight * 0.9)
})

test("keeps a 32px floor when the content is very long", () => {
  const geometry = computeThumbGeometry({
    scrollTop: 0,
    scrollHeight: 8000,
    clientHeight: 400,
    trackHeight: 400,
  })

  assert.ok(geometry.length >= THUMB_MIN_PX)
  assert.equal(geometry.length, THUMB_MIN_PX)
})

test("uses the natural share when it sits between the floor and the cap", () => {
  const trackHeight = 500
  const clientHeight = 200
  const scrollHeight = 1000
  const geometry = computeThumbGeometry({
    scrollTop: 0,
    scrollHeight,
    clientHeight,
    trackHeight,
  })
  const natural = (clientHeight / scrollHeight) * trackHeight

  assert.ok(natural > THUMB_MIN_PX)
  assert.ok(natural < trackHeight * THUMB_MAX_RATIO)
  assert.ok(Math.abs(geometry.length - natural) < 1e-6)
})

test("keeps short tracks at the 40% cap instead of a full-height thumb", () => {
  const trackHeight = 70
  const geometry = computeThumbGeometry({
    scrollTop: 0,
    scrollHeight: 90,
    clientHeight: 64,
    trackHeight,
  })

  assert.ok(geometry.length <= trackHeight * THUMB_MAX_RATIO + 1e-6)
  assert.ok(geometry.length < THUMB_MIN_PX)
  assert.ok(geometry.length < trackHeight * 0.5)
})

test("hides the thumb when the content fits in the view", () => {
  const geometry = computeThumbGeometry({
    scrollTop: 0,
    scrollHeight: 200,
    clientHeight: 200,
    trackHeight: 200,
  })

  assert.equal(geometry.hidden, true)
  assert.equal(geometry.length, 0)
  assert.equal(geometry.offset, 0)
})

test("maps scroll position and thumb drag proportionally", () => {
  const trackHeight = 500
  const clientHeight = 200
  const scrollHeight = 1000
  const scrollTop = 400
  const geometry = computeThumbGeometry({
    scrollTop,
    scrollHeight,
    clientHeight,
    trackHeight,
  })
  const usable = trackHeight - THUMB_END_INSET_PX * 2
  const maxOffset = usable - geometry.length
  const expectedOffset = (scrollTop / (scrollHeight - clientHeight)) * maxOffset

  assert.ok(Math.abs(geometry.offset - expectedOffset) < 1e-6)
  assert.ok(Math.abs(geometry.offset - 197) < 1e-6)

  const restored = scrollTopForThumbOffset({
    thumbOffset: geometry.offset,
    thumbLength: geometry.length,
    usable: geometry.usable,
    scrollHeight,
    clientHeight,
  })
  assert.ok(Math.abs(restored - scrollTop) < 1e-6)

  const atStart = scrollTopForThumbOffset({
    thumbOffset: 0,
    thumbLength: geometry.length,
    usable: geometry.usable,
    scrollHeight,
    clientHeight,
  })
  const atEnd = scrollTopForThumbOffset({
    thumbOffset: maxOffset,
    thumbLength: geometry.length,
    usable: geometry.usable,
    scrollHeight,
    clientHeight,
  })
  assert.equal(atStart, 0)
  assert.ok(Math.abs(atEnd - (scrollHeight - clientHeight)) < 1e-6)
})

test("pages by 90% of the view and clamps at the ends", () => {
  const down = pageScrollTarget({
    scrollTop: 0,
    clientHeight: 200,
    scrollHeight: 1000,
    direction: 1,
  })
  assert.equal(down, 200 * PAGE_FRACTION)

  const up = pageScrollTarget({
    scrollTop: 50,
    clientHeight: 200,
    scrollHeight: 1000,
    direction: -1,
  })
  assert.equal(up, 0)

  const nearEnd = pageScrollTarget({
    scrollTop: 760,
    clientHeight: 200,
    scrollHeight: 1000,
    direction: 1,
  })
  assert.equal(nearEnd, 800)
})

test("eases a page over 260ms and jumps immediately when motion is reduced", () => {
  assert.equal(easedScrollTop(0, 180, 0), 0)
  assert.equal(easedScrollTop(0, 180, PAGE_DURATION_MS), 180)
  const mid = easedScrollTop(0, 180, PAGE_DURATION_MS / 2)
  assert.ok(mid > 90)
  assert.ok(mid < 180)
  assert.equal(easedScrollTop(0, 180, 10, PAGE_DURATION_MS, true), 180)
})

test("eases thumb length with the 14/s curve and snaps under reduced motion", () => {
  const dt = 0.1
  const factor = 1 - Math.exp(-THUMB_EASE_RATE * dt)
  const next = stepThumbLength(10, 50, dt, false)
  assert.ok(Math.abs(next - (10 + 40 * factor)) < 1e-9)
  assert.equal(stepThumbLength(10, 50, dt, true), 50)
  assert.equal(stepThumbLength(10, 50, 0, false), 10)
})

test("reads Always when the probe scrollbar takes width", () => {
  assert.equal(scrollbarModeFromProbe(100, 85), "always")
  assert.equal(scrollbarModeFromProbe(100, 100), "when-scrolling")
  assert.equal(scrollbarModeFromProbe(48, 48), "when-scrolling")
})

test("keeps the bar visible for Always and hides it at rest for When scrolling", () => {
  const always = resolveBarVisibility({
    mode: "always",
    interacting: false,
    reducedMotion: false,
    now: 0,
    hideAt: null,
  })
  assert.equal(always.visible, true)
  assert.equal(always.hideAt, null)

  const resting = resolveBarVisibility({
    mode: "when-scrolling",
    interacting: false,
    reducedMotion: false,
    now: 0,
    hideAt: null,
  })
  assert.equal(resting.visible, false)

  assert.equal(isScrollbarActive({ hovering: true, dragging: false, scrollMoved: false }), true)
  assert.equal(isScrollbarActive({ hovering: false, dragging: true, scrollMoved: false }), true)
  assert.equal(isScrollbarActive({ hovering: false, dragging: false, scrollMoved: true }), true)
  assert.equal(isScrollbarActive({ hovering: false, dragging: false, scrollMoved: false }), false)
})

test("hides 800ms after the last activity and immediately with reduced motion", () => {
  const scrolling = resolveBarVisibility({
    mode: "when-scrolling",
    interacting: true,
    reducedMotion: false,
    now: 1_000,
    hideAt: null,
  })
  assert.equal(scrolling.visible, true)
  assert.equal(scrolling.hideAt, 1_000 + HIDE_DELAY_MS)
  assert.equal(HIDE_DELAY_MS, 800)
  assert.equal(overlayHideDelay(false), 800)
  assert.equal(overlayHideDelay(true), 0)

  const holding = resolveBarVisibility({
    mode: "when-scrolling",
    interacting: false,
    reducedMotion: false,
    now: 1_500,
    hideAt: scrolling.hideAt,
  })
  assert.equal(holding.visible, true)
  assert.equal(holding.hideAt, scrolling.hideAt)

  const hidden = resolveBarVisibility({
    mode: "when-scrolling",
    interacting: false,
    reducedMotion: false,
    now: 1_000 + HIDE_DELAY_MS,
    hideAt: scrolling.hideAt,
  })
  assert.equal(hidden.visible, false)
  assert.equal(hidden.hideAt, null)

  const reducedIdle = resolveBarVisibility({
    mode: "when-scrolling",
    interacting: false,
    reducedMotion: true,
    now: 1_500,
    hideAt: scrolling.hideAt,
  })
  assert.equal(reducedIdle.visible, false)

  const reducedActive = resolveBarVisibility({
    mode: "when-scrolling",
    interacting: true,
    reducedMotion: true,
    now: 1_500,
    hideAt: null,
  })
  assert.equal(reducedActive.visible, true)
  assert.equal(reducedActive.hideAt, null)
})

test("thumb length helper matches the geometry cap and floor", () => {
  assert.equal(computeThumbLength(0.95, 500), 500 * THUMB_MAX_RATIO)
  assert.equal(computeThumbLength(0.01, 400), THUMB_MIN_PX)
  assert.equal(computeThumbLength(0.9, 0), 0)
})

test("keeps the scrollbar lane off when a short menu does not overflow", () => {
  const resting = resolveScrollLane(initialScrollLaneState(), 96, 96)
  assert.equal(resting.laneActive, false)
  assert.equal(resting.suppressed, false)

  const subpixel = resolveScrollLane(initialScrollLaneState(), 96 + SCROLL_LANE_ON_PX, 96)
  assert.equal(subpixel.laneActive, false)
})

test("reserves the scrollbar lane only while the content overflows", () => {
  const opened = resolveScrollLane(initialScrollLaneState(), 480, 200)
  assert.equal(opened.laneActive, true)

  const stillOpen = resolveScrollLane(opened, 480, 200)
  assert.equal(stillOpen.laneActive, true)
  assert.equal(stillOpen.suppressed, false)

  const closed = resolveScrollLane(stillOpen, 180, 200)
  assert.equal(closed.laneActive, false)
  assert.equal(closed.released, true)

  const staysClosed = resolveScrollLane(closed, 180, 200)
  assert.equal(staysClosed.laneActive, false)
  assert.equal(staysClosed.suppressed, false)
})

test("freezes the lane off when a wrap boundary would toggle it every frame", () => {
  const turnedOn = resolveScrollLane(initialScrollLaneState(), 204, 200)
  assert.equal(turnedOn.laneActive, true)

  const turnedOff = resolveScrollLane(turnedOn, 200, 200)
  assert.equal(turnedOff.laneActive, false)
  assert.equal(turnedOff.released, true)

  const contradicted = resolveScrollLane(turnedOff, 204, 200)
  assert.equal(contradicted.laneActive, false)
  assert.equal(contradicted.suppressed, true)

  const stillQuiet = resolveScrollLane(contradicted, 208, 200)
  assert.equal(stillQuiet.laneActive, false)
  assert.equal(stillQuiet.suppressed, true)

  const rearmed = resolveScrollLane(stillQuiet, 200 + SCROLL_LANE_REARM_PX + 1, 200)
  assert.equal(rearmed.laneActive, true)
  assert.equal(rearmed.suppressed, false)
})
