import fs from "node:fs"

const input = fs.readFileSync(0, "utf8")
process.stdout.write(input)
const passed = [...input.matchAll(/test result: ok\. (\d+) passed/g)].reduce(
  (sum, match) => sum + Number(match[1]),
  0,
)
if (passed < 1) {
  console.error("named cargo test step ran 0 tests")
  process.exit(1)
}
