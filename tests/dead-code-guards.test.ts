import assert from "node:assert/strict"
import fs from "node:fs"
import test from "node:test"

test("migrated dead helpers, files, and removed HTTP MCP stay deleted", () => {
  const catalog = fs.readFileSync(
    new URL("../crates/dw-core/src/catalog.rs", import.meta.url),
    "utf8",
  )
  const paths = fs.readFileSync(new URL("../crates/dw-core/src/paths.rs", import.meta.url), "utf8")
  const protocol = fs.readFileSync(
    new URL("../crates/dw-mcp/src/protocol.rs", import.meta.url),
    "utf8",
  )
  assert.equal(catalog.includes("fn is_valid_http_url"), false)
  assert.equal(paths.includes("fn sync_socket_file"), false)
  assert.equal(protocol.includes("allow(dead_code)"), false)
  assert.match(protocol, /jsonrpc/)

  for (const deletedPath of [
    "../crates/dw-mcp/src/http.rs",
    "../src/components/dw/voice-sample-selector.tsx",
    "../src/components/ui/button.tsx",
    "../src/lib/options.ts",
    "../src/utils/serial-debounced-saver.ts",
  ]) {
    assert.equal(
      fs.existsSync(new URL(deletedPath, import.meta.url)),
      false,
      `${deletedPath} should remain deleted`,
    )
  }
})
