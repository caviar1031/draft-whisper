import assert from "node:assert/strict"
import fs from "node:fs"
import test from "node:test"

test("about section links are explicitly allowlisted in Tauri capabilities and use Kubai Icons", () => {
  const source = fs.readFileSync(
    new URL("../src/components/dw/about-section.tsx", import.meta.url),
    "utf8",
  )
  const capability = JSON.parse(
    fs.readFileSync(new URL("../src-tauri/capabilities/default.json", import.meta.url), "utf8"),
  ) as {
    permissions: Array<string | { identifier: string; allow?: Array<{ url: string }> }>
  }

  assert.equal(source.includes("lucide-react"), false)
  assert.equal(source.includes("<svg"), false)
  assert.match(source, /from "kubai-icons-react\/line"/)

  const openerPerm = capability.permissions.find(
    (entry): entry is { identifier: string; allow?: Array<{ url: string }> } =>
      typeof entry === "object" && entry.identifier === "opener:allow-open-url",
  )
  assert.ok(openerPerm)
  const allowedUrls = new Set((openerPerm.allow ?? []).map((entry) => entry.url))

  const urlsInSource = source.match(/https:\/\/[^"'\s`]+/g) ?? []
  assert.ok(urlsInSource.length >= 12)
  for (const url of urlsInSource) {
    assert.equal(allowedUrls.has(url), true, `URL missing from Tauri opener allowlist: ${url}`)
  }
})
