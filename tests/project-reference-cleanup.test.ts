import assert from "node:assert/strict"
import fs from "node:fs"
import test from "node:test"

test("project reference cleanup writes dw-core instead of localStorage", () => {
  const source = fs.readFileSync(new URL("../src/stores/project-store.ts", import.meta.url), "utf8")
  const start = source.indexOf("export async function clearVoiceSampleReferences")
  assert.ok(start > 0, "cleanup helpers should live in the project store")
  const cleanup = source.slice(start)
  assert.equal(cleanup.includes("localStorage"), false)
  assert.match(cleanup, /countCoreApiConfigReferences/)
  assert.match(cleanup, /reassignCoreApiConfigReferences/)
  assert.match(cleanup, /clearCoreVoiceResourceReferences/)
  assert.match(cleanup, /clearCoreVoiceSampleReferences/)
})
