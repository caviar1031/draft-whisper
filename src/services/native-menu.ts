import { Menu, MenuItem } from "@tauri-apps/api/menu"

let latestRequest = 0

export async function popupNativeMenu(entries: { text: string; action: () => void }[]) {
  const request = ++latestRequest
  // Keep item resources alive for their action channels until native tracking ends.
  const items: MenuItem[] = []
  let menu: Menu | undefined
  try {
    for (const entry of entries) {
      items.push(await MenuItem.new({ ...entry }))
      if (request !== latestRequest) return
    }
    menu = await Menu.new({ items })
    if (request === latestRequest) await menu.popup()
  } finally {
    await Promise.all([menu?.close(), ...items.map((item) => item.close())])
  }
}
