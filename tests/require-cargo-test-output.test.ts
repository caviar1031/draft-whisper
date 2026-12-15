import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import test from "node:test"

function run(output: string) {
  return spawnSync("node", ["scripts/require-cargo-test-output.mjs"], {
    input: output,
    encoding: "utf8",
  })
}

test("a named cargo test step fails when it runs 0 tests", () => {
  const result = run(
    "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
  )
  assert.equal(result.status, 1)
  assert.match(result.stderr, /0 tests/)
})

test("a named cargo test step passes when at least one test passed", () => {
  const result = run(
    "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out\n\nrunning 1 test\ntest credentials::tests::stores_api_keys_in_system_credential_store ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
  )
  assert.equal(result.status, 0)
})
