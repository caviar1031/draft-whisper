import assert from "node:assert/strict"
import { registerHooks } from "node:module"
import path from "node:path"
import test from "node:test"
import { pathToFileURL } from "node:url"
import { createDefaultProject, projectStorageKey } from "../src/utils/project-persistence.ts"

const sourceRoot = path.resolve(import.meta.dirname, "../src")

function sentence(id: string, text: string) {
  return {
    id,
    text,
    styleInstruction: "",
    status: "completed" as const,
    audioPath: null,
    audioHistory: [],
    duration: null,
  }
}

function installLocalStorage(records: Map<string, string>) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage")
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (key: string) => records.get(key) ?? null,
      setItem: (key: string, value: string) => records.set(key, value),
      removeItem: (key: string) => records.delete(key),
      get length() {
        return records.size
      },
      key: (index: number) => [...records.keys()][index] ?? null,
    },
  })
  return previous
}

function projectRecord(text: string, id: string) {
  return JSON.stringify({
    ...createDefaultProject(),
    sentences: [sentence(id, text)],
  })
}

async function loadHarness(caseId: string) {
  const writes: Array<{ projectName: string | null; text: string | null }> = []
  Object.assign(globalThis, {
    __dwWrites: writes,
    __dwBeforeDefault: null as null | (() => void),
    __dwSettingsProject: "Episode",
    __dwCoreDefault: {
      ...createDefaultProject(),
      revision: 4,
      updatedAt: 4,
      sentences: [sentence("core-sentence", "Core default script")],
    },
  })
  const settingsModule = `data:text/javascript,${encodeURIComponent(
    `export const useSettingsStore = {
  getState: () => ({
    project: globalThis.__dwSettingsProject,
    apiConfigs: [],
    defaultApiConfigId: null,
    setProject(project) { globalThis.__dwSettingsProject = project },
  }),
}`,
  )}`
  const coreModule = `data:text/javascript,${encodeURIComponent(
    `export function isTauriRuntime() { return true }
export function getCoreProject(name) {
  if (name != null) return Promise.reject(new Error("Project does not exist: " + name))
  const ready = globalThis.__dwBeforeDefault
    ? Promise.resolve(globalThis.__dwBeforeDefault())
    : Promise.resolve()
  return ready.then(() => JSON.parse(JSON.stringify(globalThis.__dwCoreDefault)))
}
export function saveCoreProject(projectName, project) {
  globalThis.__dwWrites.push({
    projectName,
    text: project?.sentences?.[0]?.text ?? null,
  })
  return Promise.resolve(project)
}
export function getCoreSettings() { return Promise.resolve({}) }
export function listCoreVoiceDesigns() { return Promise.resolve([]) }
export function listCoreVoiceSamples() { return Promise.resolve([]) }
export function migrateLegacyStorage() { return Promise.resolve(false) }
export function subscribeCoreEvents() { return Promise.resolve(() => {}) }
export function saveCoreVoiceDesigns(designs) { return Promise.resolve(designs) }
export function saveCoreVoiceSamples(samples) { return Promise.resolve(samples) }
export function clearCoreVoiceSampleReferences() { return Promise.resolve() }
export function clearCoreVoiceResourceReferences() { return Promise.resolve() }
export function countCoreApiConfigReferences() { return Promise.resolve(0) }
export function reassignCoreApiConfigReferences() { return Promise.resolve() }`,
  )}`
  const storeUrl = pathToFileURL(path.join(sourceRoot, "stores/project-store.ts"))
  storeUrl.searchParams.set("case", caseId)
  const hookUrl = pathToFileURL(path.join(sourceRoot, "hooks/use-core-sync.ts"))
  hookUrl.searchParams.set("case", caseId)
  const hooks = registerHooks({
    resolve(specifier, context, nextResolve) {
      if (specifier === "@/stores/settings-store") {
        return { url: settingsModule, shortCircuit: true }
      }
      if (specifier === "@/services/core") {
        return { url: coreModule, shortCircuit: true }
      }
      if (specifier === "@/stores/project-store") {
        return { url: storeUrl.href, shortCircuit: true }
      }
      if (specifier.startsWith("@/")) {
        return nextResolve(
          pathToFileURL(path.join(sourceRoot, `${specifier.slice(2)}.ts`)).href,
          context,
        )
      }
      return nextResolve(specifier, context)
    },
  })
  const store = await import(storeUrl.href)
  const hook = await import(hookUrl.href)
  return { writes, hooks, ...store, ...hook }
}

test("startup shows the default dw-core project when the saved project is gone", async () => {
  const records = new Map<string, string>([
    [projectStorageKey("Episode"), projectRecord("Old episode script", "episode-sentence")],
    [projectStorageKey(null), projectRecord("Stale local default", "stale-sentence")],
  ])
  const previousStorage = installLocalStorage(records)
  let hooks: { deregister: () => void } | null = null
  try {
    const harness = await loadHarness("missing-episode")
    hooks = harness.hooks
    const { flushCurrentProject, recoverMissingCoreProject, useProjectStore, writes } = harness
    // App loads the saved name before dw-core hydration.
    useProjectStore.getState().loadProject("Episode")
    const coreDefault = (globalThis as { __dwCoreDefault: { sentences: unknown[] } })
      .__dwCoreDefault
    // The hydration guard must keep ignoring a default-project payload while
    // another project is current. That is why the fallback cannot call it alone.
    useProjectStore.getState().hydrateFromCore(null, coreDefault as never)
    assert.equal(useProjectStore.getState().currentProject, "Episode")
    assert.equal(useProjectStore.getState().sentences[0]?.text, "Old episode script")

    await recoverMissingCoreProject("Episode")
    assert.equal(useProjectStore.getState().currentProject, null)
    assert.equal(useProjectStore.getState().sentences[0]?.text, "Core default script")
    assert.equal((globalThis as { __dwSettingsProject: string | null }).__dwSettingsProject, null)
    assert.notEqual(useProjectStore.getState().sentences[0]?.text, "Stale local default")

    useProjectStore.getState().updateSentence("core-sentence", {
      text: "Edited on the default project",
    })
    await flushCurrentProject()
    assert.deepEqual(writes, [{ projectName: null, text: "Edited on the default project" }])
  } finally {
    hooks?.deregister()
    if (previousStorage) Object.defineProperty(globalThis, "localStorage", previousStorage)
    else Reflect.deleteProperty(globalThis, "localStorage")
  }
})

test("fallback does not replace a project selected while the default document loads", async () => {
  const records = new Map<string, string>([
    [projectStorageKey("Episode"), projectRecord("Old episode script", "episode-sentence")],
    [projectStorageKey("Other"), projectRecord("Other script", "other-sentence")],
    [projectStorageKey(null), projectRecord("Stale local default", "stale-sentence")],
  ])
  const previousStorage = installLocalStorage(records)
  let hooks: { deregister: () => void } | null = null
  try {
    const harness = await loadHarness("switched-away")
    hooks = harness.hooks
    const { recoverMissingCoreProject, useProjectStore, writes } = harness
    useProjectStore.getState().loadProject("Episode")
    ;(globalThis as { __dwBeforeDefault: () => void }).__dwBeforeDefault = () => {
      useProjectStore.getState().loadProject("Other")
    }
    await recoverMissingCoreProject("Episode")
    assert.equal(useProjectStore.getState().currentProject, "Other")
    assert.equal(useProjectStore.getState().sentences[0]?.text, "Other script")
    assert.deepEqual(writes, [])
  } finally {
    hooks?.deregister()
    if (previousStorage) Object.defineProperty(globalThis, "localStorage", previousStorage)
    else Reflect.deleteProperty(globalThis, "localStorage")
  }
})
