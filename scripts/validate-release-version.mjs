import fs from "node:fs"

const stableVersionPattern = /^\d+\.\d+\.\d+$/
const releaseTagPattern = /^v\d+\.\d+\.\d+$/
const releaseTag = process.env.RELEASE_TAG || process.argv[2]

const packageJson = JSON.parse(fs.readFileSync("package.json", "utf8"))
const packageVersion = packageJson.version
const tauriVersion = JSON.parse(fs.readFileSync("src-tauri/tauri.conf.json", "utf8")).version
const rootCargoToml = fs.readFileSync("Cargo.toml", "utf8")
const workspaceVersion = rootCargoToml.match(
  /\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m,
)?.[1]

const workspaceMembers = [
  "crates/dw-core/Cargo.toml",
  "crates/dw-mcp/Cargo.toml",
  "crates/dw-cli/Cargo.toml",
  "src-tauri/Cargo.toml",
]

function resolveMemberVersion(tomlPath) {
  const content = fs.readFileSync(tomlPath, "utf8")
  if (/^version\.workspace\s*=\s*true\s*$/m.test(content)) {
    return workspaceVersion
  }
  return content.match(/^version\s*=\s*"([^"]+)"/m)?.[1]
}

const versions = {
  packageVersion,
  tauriVersion,
  workspaceVersion,
}

for (const member of workspaceMembers) {
  versions[member] = resolveMemberVersion(member)
}

if (
  Object.values(versions).some((value) => !value) ||
  new Set(Object.values(versions)).size !== 1
) {
  throw new Error(`Version mismatch: ${JSON.stringify(versions)}`)
}

if (!stableVersionPattern.test(packageVersion)) {
  throw new Error(`Project version must be stable semver, got ${packageVersion}`)
}

if (releaseTag) {
  if (!releaseTagPattern.test(releaseTag)) {
    throw new Error(`Release tag must match v<major>.<minor>.<patch>, got ${releaseTag}`)
  }

  if (releaseTag.slice(1) !== packageVersion) {
    throw new Error(`Release tag ${releaseTag} does not match project version ${packageVersion}`)
  }
}

console.log(
  releaseTag
    ? `Validated DraftWhisper ${releaseTag}`
    : `Validated DraftWhisper version metadata (${packageVersion})`,
)
