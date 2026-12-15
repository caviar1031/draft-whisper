import { execSync } from "node:child_process"
import fs from "node:fs"
import path from "node:path"

const root = path.resolve(import.meta.dirname, "..")
const args = new Set(process.argv.slice(2))
const target = process.env.DW_SIDECAR_TARGET || process.env.MCP_SIDECAR_TARGET || hostTriple()
const profile = args.has("--dev")
  ? "dev"
  : process.env.DW_SIDECAR_PROFILE || process.env.MCP_SIDECAR_PROFILE || "release"
const isWindows = target.includes("windows")
const exeName = isWindows ? "draft-whisper-cli.exe" : "draft-whisper-cli"
const lockedFlag = process.env.DW_SIDECAR_UNLOCKED === "1" ? "" : " --locked"
const offlineFlag = process.env.DW_SIDECAR_OFFLINE === "1" ? " --offline" : ""

execSync(
  `cargo build${lockedFlag} --profile ${profile} -p dw-cli --bin draft-whisper-cli --target ${target}${offlineFlag}`,
  { cwd: root, stdio: "inherit" },
)

const targetDir = process.env.CARGO_TARGET_DIR
  ? path.resolve(root, process.env.CARGO_TARGET_DIR)
  : path.join(root, "target")
const profileDir = profile === "dev" ? "debug" : profile
const built = path.join(targetDir, target, profileDir, exeName)
const destDir = path.join(root, "src-tauri", "binaries")
const destName = isWindows ? `draft-whisper-cli-${target}.exe` : `draft-whisper-cli-${target}`
fs.mkdirSync(destDir, { recursive: true })
fs.copyFileSync(built, path.join(destDir, destName))

function hostTriple() {
  const output = execSync("rustc -vV", { encoding: "utf8" })
  const host = output.split("\n").find((line) => line.startsWith("host: "))
  if (!host) throw new Error("rustc -vV did not report a host triple")
  return host.slice("host: ".length).trim()
}
