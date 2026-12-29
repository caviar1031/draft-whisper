import assert from "node:assert/strict"
import test from "node:test"
import { Menu, MenuItem } from "@tauri-apps/api/menu"
import { popupNativeMenu } from "../src/services/native-menu.ts"

test("a faster second right-click supersedes pending items and uses its own audio", async (t) => {
  const closed: string[] = []
  const actions: string[] = []
  const first = Promise.withResolvers<void>()
  let pending = true
  t.mock.method(MenuItem, "new", async ({ text, action }) => {
    if (pending) {
      pending = false
      await first.promise
    }
    return { action, close: () => closed.push(text) }
  })
  t.mock.method(Menu, "new", async ({ items }) => ({
    popup: () => {
      assert.deepEqual(closed, [])
      for (const item of items) item.action()
    },
    close: () => closed.push("menu"),
  }))
  const open = (path: string) =>
    popupNativeMenu(
      ["copy", "reveal"].map((text) => ({
        text,
        action: () => actions.push(`${text} ${path}`),
      })),
    )
  const slow = open("A.wav")
  await open("B.wav")
  first.resolve()
  await slow
  assert.deepEqual(actions, ["copy B.wav", "reveal B.wav"])
  assert.deepEqual(closed.sort(), ["copy", "copy", "menu", "reveal"])
})

test("dismissal and popup failure release native resources without firing actions", async (t) => {
  const close = t.mock.fn()
  const action = t.mock.fn()
  t.mock.method(MenuItem, "new", async () => ({ close }))
  let fail = false
  t.mock.method(Menu, "new", async () => ({
    popup: async () => {
      if (fail) throw new Error("popup failed")
    },
    close,
  }))
  const open = () => popupNativeMenu([{ text: "Copy", action }])
  await open()
  fail = true
  await assert.rejects(open(), /popup failed/)
  assert.equal(action.mock.callCount(), 0)
  assert.equal(close.mock.callCount(), 4)
})
