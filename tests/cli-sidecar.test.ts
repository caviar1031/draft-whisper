import assert from "node:assert/strict"
import fs from "node:fs"
import test from "node:test"

test("the packaged app bundles the unified draft-whisper CLI sidecar", () => {
  const config = JSON.parse(
    fs.readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"),
  )
  assert.deepEqual(config.bundle.externalBin, ["binaries/draft-whisper-cli"])
  assert.match(config.build.beforeDevCommand, /prepare-cli-sidecar/)
  assert.match(config.build.beforeBuildCommand, /prepare-cli-sidecar/)
  const script = fs.readFileSync(
    new URL("../scripts/prepare-cli-sidecar.mjs", import.meta.url),
    "utf8",
  )
  assert.match(script, /-p dw-cli --bin draft-whisper-cli/)
  assert.match(script, /draft-whisper-cli-\$\{target\}/)
})
