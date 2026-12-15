import assert from "node:assert/strict"
import fs from "node:fs"
import test from "node:test"

test("agent integration UI is minimal 2-row CLI/Agent layout with Kubai Icons and clean copy", () => {
  const source = fs.readFileSync(
    new URL("../src/components/dw/agent-integration-section.tsx", import.meta.url),
    "utf8",
  )
  assert.equal(source.includes("127.0.0.1:19879"), false)
  assert.equal(source.includes("lucide-react"), false)
  assert.equal(/ai-native/i.test(source), false)
  assert.equal(source.includes("reinstallCli"), false)
  assert.match(source, /from "kubai-icons-react\/line"/)
  assert.match(source, /\bTrash\b/)
  assert.match(source, /installCli/)
  assert.match(source, /uninstallCli/)
  assert.match(source, /getAgentInfo/)
  assert.match(source, /settings\.agent\.cliLabel/)
  assert.match(source, /settings\.agent\.installCli/)
  assert.match(source, /settings\.agent\.uninstallCli/)
  assert.match(source, /settings\.agent\.copyPrompt/)

  for (const localeFile of ["../src/locales/zh-CN.json", "../src/locales/en.json"]) {
    const locale = JSON.parse(fs.readFileSync(new URL(localeFile, import.meta.url), "utf8"))
    const agent = locale.settings.agent
    assert.equal(/ai-native/i.test(JSON.stringify(agent)), false)
    assert.ok(agent.cliLabel)
    assert.ok(agent.installCli)
    assert.ok(agent.uninstallCli)
    assert.ok(agent.uninstallingCli)
    assert.ok(agent.copyPrompt)
  }

  const settingsCss = fs.readFileSync(
    new URL("../src/styles/components/settings.css", import.meta.url),
    "utf8",
  )
  const settingsPageBlock = settingsCss.match(/\.dw-settings-page\s*\{[^}]*\}/)?.[0] ?? ""
  assert.match(settingsPageBlock, /user-select:\s*none/)
  assert.equal(settingsPageBlock.includes("user-select: text"), false)
})
