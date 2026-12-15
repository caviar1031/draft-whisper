import assert from "node:assert/strict"
import fs from "node:fs"
import path from "node:path"
import test from "node:test"
import { parse } from "@babel/parser"
import * as ast from "@babel/types"

const projectRoot = path.resolve(import.meta.dirname, "..")
const sourceRoot = path.join(projectRoot, "src")
const localesRoot = path.join(sourceRoot, "locales")

function parseSource(filePath: string): ast.File {
  return parse(fs.readFileSync(filePath, "utf8"), {
    sourceType: "module",
    plugins: filePath.endsWith(".tsx") ? ["typescript", "jsx"] : ["typescript"],
  })
}

function unwrap(node: ast.Node | null | undefined): ast.Node | undefined {
  let current = node ?? undefined
  while (
    ast.isTSAsExpression(current) ||
    ast.isTSSatisfiesExpression(current) ||
    ast.isParenthesizedExpression(current) ||
    ast.isTSTypeAssertion(current)
  ) {
    current = current.expression
  }
  return current
}

function flattenJsonKeys(value: unknown, prefix = "", keys = new Set<string>()): Set<string> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return keys
  for (const [name, child] of Object.entries(value)) {
    const key = prefix ? `${prefix}.${name}` : name
    if (typeof child === "object" && child !== null && !Array.isArray(child)) {
      flattenJsonKeys(child, key, keys)
    } else {
      keys.add(key)
    }
  }
  return keys
}

function getStaticKeysFromArgument(argument: ast.Node | undefined, keys: Set<string>) {
  const value = unwrap(argument)
  if (ast.isStringLiteral(value)) {
    keys.add(value.value)
  } else if (ast.isTemplateLiteral(value) && value.expressions.length === 0) {
    keys.add(value.quasis[0].value.cooked ?? value.quasis[0].value.raw)
  } else if (ast.isConditionalExpression(value)) {
    getStaticKeysFromArgument(value.consequent, keys)
    getStaticKeysFromArgument(value.alternate, keys)
  }
}

function listSourceFiles(directory: string): string[] {
  const files: string[] = []
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const filePath = path.join(directory, entry.name)
    if (entry.isDirectory()) files.push(...listSourceFiles(filePath))
    else if (/\.(ts|tsx)$/.test(entry.name)) files.push(filePath)
  }
  return files
}

function collectStaticTranslationKeys(): Set<string> {
  const keys = new Set<string>()
  for (const filePath of listSourceFiles(sourceRoot)) {
    ast.traverseFast(parseSource(filePath), (node) => {
      if (!ast.isCallExpression(node)) return
      const expression = node.callee
      const isTranslationCall =
        ast.isIdentifier(expression, { name: "t" }) ||
        (ast.isMemberExpression(expression) &&
          !expression.computed &&
          ast.isIdentifier(expression.property, { name: "t" }))
      if (isTranslationCall) getStaticKeysFromArgument(node.arguments[0], keys)
    })
  }
  return keys
}

test("all static translation calls exist in both locales", () => {
  const usedKeys = collectStaticTranslationKeys()
  assert.ok(usedKeys.size > 0, "Translation calls must be found")
  const missing: string[] = []
  for (const locale of ["zh-CN", "en"]) {
    const localePath = path.join(localesRoot, `${locale}.json`)
    const parsed = JSON.parse(fs.readFileSync(localePath, "utf8")) as unknown
    const keys = flattenJsonKeys(parsed)
    assert.ok(keys.size > 0, `Translation resources must exist for ${locale}`)
    for (const key of usedKeys) {
      if (!keys.has(key)) missing.push(`${locale}:${key}`)
    }
  }
  assert.deepEqual(missing, [])
})
