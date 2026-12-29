import assert from "node:assert/strict"
import test from "node:test"
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks"
import { JSDOM } from "jsdom"
import { act, createElement } from "react"
import { createServer } from "vite"

test("sentence context menu delivers delayed actions to the clicked card only", async (t) => {
  const { window } = new JSDOM("<div id='root'></div>")
  Object.assign(globalThis, { window, document: window.document, IS_REACT_ACT_ENVIRONMENT: true })
  const server = await createServer({
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true },
  })
  t.after(async () => {
    clearMocks()
    await server.close()
    window.close()
    for (const key of ["window", "document", "IS_REACT_ACT_ENVIRONMENT"]) {
      Reflect.deleteProperty(globalThis, key)
    }
  })
  const { createRoot } = await import("react-dom/client")
  const { default: i18n } = await server.ssrLoadModule("/src/i18n.ts")
  await i18n.changeLanguage("en")
  const { SentenceCard } = await server.ssrLoadModule("/src/components/dw/sentence-card.tsx")
  const root = createRoot(document.getElementById("root")!)
  const actions = new Map<number, () => void>()
  const calls: [string, string][] = []
  const pending = Promise.withResolvers<void>()
  let id = 0
  let popups = 0
  mockIPC(async (cmd, args) => {
    if (cmd === "plugin:menu|new") {
      const rid = ++id
      if (args.kind === "MenuItem") actions.set(rid, args.handler.onmessage)
      return [rid, String(rid)]
    }
    if (cmd === "plugin:menu|popup") {
      popups++
      return
    }
    if (cmd === "plugin:resources|close") {
      actions.delete(args.rid)
      return
    }
    calls.push([cmd, args.path])
    if (calls.length === 3) throw new Error("clipboard unavailable")
    if (calls.length === 4) await pending.promise
  })

  await act(async () => {
    root.render(
      ["A", "B", "C"].map((id, index) =>
        createElement(SentenceCard, {
          key: id,
          index,
          view: "ready",
          sentence: { id, text: id, audioPath: index === 2 ? null : `${id}.wav`, audioHistory: [] },
        }),
      ),
    )
  })
  const [a, b, empty] = document.querySelectorAll(".dw-sentence-card")
  async function rightClick(card: Element) {
    const event = new window.MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      button: 2,
    })
    await act(async () => {
      card.dispatchEvent(event)
    })
    return event.defaultPrevented
  }
  async function select(card: Element, index: number) {
    assert.equal(await rightClick(card), true)
    // The native event arrives in a later turn, after popup() has resolved.
    assert.equal(actions.size, 2)
    await act(async () => {
      Array.from(actions.values())[index]()
    })
  }
  assert.equal(await rightClick(empty), false)
  assert.equal(popups, 0)
  const timer = t.mock.method(window, "setTimeout", () => 1)
  await select(b, 0)
  assert.equal(b.querySelector('[role="status"]')?.textContent, "Copied")
  assert.equal(a.querySelector('[role="status"]'), null)
  const hide = timer.mock.calls.find((call) => call.arguments[1] === 1500)?.arguments[0]
  assert.equal(typeof hide, "function")
  await act(async () => hide())
  assert.equal(b.querySelector('[role="status"]'), null)
  await select(a, 1)
  await select(a, 0)
  assert.match(a.textContent, /clipboard unavailable/)
  await select(b, 0)
  await act(async () => root.unmount())
  timer.mock.resetCalls()
  await act(async () => pending.resolve())
  assert.equal(
    timer.mock.calls.some((call) => call.arguments[1] === 1500),
    false,
  )
  assert.deepEqual(calls, [
    ["tts_copy_to_clipboard", "B.wav"],
    ["tts_show_in_finder", "A.wav"],
    ["tts_copy_to_clipboard", "A.wav"],
    ["tts_copy_to_clipboard", "B.wav"],
  ])
  assert.equal(popups, 4)
})
