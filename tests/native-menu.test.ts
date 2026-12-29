import assert from "node:assert/strict"
import test from "node:test"
import { Menu, MenuItem } from "@tauri-apps/api/menu"
import { disposeNativeMenu, popupNativeMenu } from "../src/services/native-menu.ts"

test("a second right-click supersedes pending items and retains only the latest popup", async (t) => {
  const closed: string[] = []
  const first = Promise.withResolvers<void>()
  t.mock.method(MenuItem, "new", async ({ text }) => {
    if (text === "A") await first.promise
    return { close: () => closed.push(text) }
  })
  const popup = t.mock.fn()
  t.mock.method(Menu, "new", async () => ({ popup, close: () => closed.push("menu") }))
  const open = (text: string) => popupNativeMenu([{ text, action: t.mock.fn() }])

  const slow = open("A")
  await open("B")
  first.resolve()
  await slow
  assert.equal(popup.mock.callCount(), 1)
  assert.deepEqual(closed, ["A"])

  await open("C")
  assert.deepEqual(closed.sort(), ["A", "B", "menu"])
  await disposeNativeMenu()
  await disposeNativeMenu()
  assert.deepEqual(closed.sort(), ["A", "B", "C", "menu", "menu"])
})

test("window close cancels a pending popup and releases partially created items", async (t) => {
  const first = Promise.withResolvers<void>()
  const close = t.mock.fn()
  t.mock.method(MenuItem, "new", async () => {
    await first.promise
    return { close }
  })
  const createMenu = t.mock.method(Menu, "new", t.mock.fn())
  const pending = popupNativeMenu([{ text: "Copy", action: t.mock.fn() }])
  await disposeNativeMenu()
  first.resolve()
  await pending
  assert.equal(createMenu.mock.callCount(), 0)
  assert.equal(close.mock.callCount(), 1)
})

test("cleanup failures do not mask the popup error or prevent other releases", async (t) => {
  const close = t.mock.fn(async () => {
    throw new Error("close failed")
  })
  t.mock.method(MenuItem, "new", async () => ({ close }))
  t.mock.method(Menu, "new", async () => ({
    popup: async () => {
      throw new Error("popup failed")
    },
    close,
  }))
  await assert.rejects(popupNativeMenu([{ text: "Copy", action: t.mock.fn() }]), /popup failed/)
  assert.equal(close.mock.callCount(), 2)
})
