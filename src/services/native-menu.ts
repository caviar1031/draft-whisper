import { Menu, MenuItem } from "@tauri-apps/api/menu"

interface MenuResources {
  items: MenuItem[]
  menu?: Menu
}

let latestRequest = 0
let retained: MenuResources | undefined

async function release({ menu, items }: MenuResources) {
  // Try every resource without masking a creation or popup error.
  await Promise.allSettled([menu, ...items].map(async (resource) => resource?.close()))
}

async function releaseRetained() {
  const previous = retained
  retained = undefined
  if (previous) await release(previous)
}

export function disposeNativeMenu() {
  ++latestRequest
  return releaseRetained()
}

export async function popupNativeMenu(entries: { text: string; action: () => void }[]) {
  const request = ++latestRequest
  const current: MenuResources = { items: [] }
  try {
    for (const entry of entries) {
      current.items.push(await MenuItem.new({ ...entry }))
      if (request !== latestRequest) return
    }
    current.menu = await Menu.new({ items: current.items })
    if (request !== latestRequest) return

    // Tauri can deliver the selection after popup() resolves. Keep one set of
    // action channels until the next popup or window close.
    await releaseRetained()
    if (request !== latestRequest) return
    await current.menu.popup()
    if (request === latestRequest) retained = current
  } finally {
    if (current !== retained) await release(current)
  }
}
