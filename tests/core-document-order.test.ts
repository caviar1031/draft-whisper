import assert from "node:assert/strict"
import { registerHooks } from "node:module"
import path from "node:path"
import test from "node:test"
import { pathToFileURL } from "node:url"

const sourceRoot = path.resolve(import.meta.dirname, "../src")

function installLocalStorage(): () => void {
  const records = new Map<string, string>()
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window")
  const createdWindow = typeof globalThis.window === "undefined"
  if (createdWindow) {
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: globalThis,
    })
  }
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
  return () => {
    if (previous) Object.defineProperty(globalThis, "localStorage", previous)
    else Reflect.deleteProperty(globalThis, "localStorage")
    if (createdWindow) {
      if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow)
      else Reflect.deleteProperty(globalThis, "window")
    }
  }
}

function coreModule() {
  return `data:text/javascript,${encodeURIComponent(
    `export function isTauriRuntime() { return true }
function track(label, wait) {
  globalThis.__dwEvents.push("start:" + label)
  return (async () => {
    if (wait) await globalThis.__dwGate
    globalThis.__dwApplied = label
    globalThis.__dwEvents.push("end:" + label)
  })()
}
export function saveCoreSettings(settings) {
  return track(settings.theme, settings.theme === "light").then(() => settings)
}
export function saveCoreVoiceDesigns(designs) {
  const label = designs.map((design) => design.name).join(",")
  return track(label, label === "First").then(() => designs)
}
export function saveCoreVoiceSamples(samples) {
  const label = samples.map((sample) => sample.name).join(",")
  return track(label, samples.length === 1).then(() => samples)
}
export function getCoreSettings() { return Promise.resolve({}) }
export function getCoreProject() { return Promise.resolve({}) }
export function saveCoreProject() { return Promise.resolve({}) }
export function listCoreVoiceDesigns() { return Promise.resolve([]) }
export function listCoreVoiceSamples() { return Promise.resolve([]) }
export function migrateLegacyStorage() { return Promise.resolve(false) }
export function subscribeCoreEvents() { return Promise.resolve(() => {}) }
export function clearCoreVoiceSampleReferences() { return Promise.resolve() }
export function clearCoreVoiceResourceReferences() { return Promise.resolve() }
export function countCoreApiConfigReferences() { return Promise.resolve(0) }
export function reassignCoreApiConfigReferences() { return Promise.resolve() }`,
  )}`
}

async function importStore(specifier: string, caseId: string) {
  const events: string[] = []
  let release = () => {}
  const gate = new Promise<void>((resolve) => {
    release = resolve
  })
  Object.assign(globalThis, {
    __dwEvents: events,
    __dwGate: gate,
    __dwApplied: null,
  })
  const storeUrl = pathToFileURL(path.join(sourceRoot, specifier))
  storeUrl.searchParams.set("case", caseId)
  const hooks = registerHooks({
    resolve(specifierToResolve, context, nextResolve) {
      if (specifierToResolve === "@/services/core") {
        return { url: coreModule(), shortCircuit: true }
      }
      if (specifierToResolve.startsWith("@/")) {
        return nextResolve(
          pathToFileURL(path.join(sourceRoot, `${specifierToResolve.slice(2)}.ts`)).href,
          context,
        )
      }
      return nextResolve(specifierToResolve, context)
    },
  })
  const imported = await import(storeUrl.href)
  return {
    imported,
    events,
    release,
    hooks,
  }
}

async function finishWrites(events: string[], release: () => void) {
  await new Promise((resolve) => setTimeout(resolve, 0))
  release()
  const started = Date.now()
  while (events.filter((event) => event.startsWith("end:")).length < 2) {
    if (Date.now() - started > 2000) {
      throw new Error(`timed out waiting for document writes: ${events.join(" ")}`)
    }
    await new Promise((resolve) => setTimeout(resolve, 10))
  }
}

function design(name: string) {
  return {
    id: "design-1",
    name,
    prompt: name,
    previewAudioPath: null,
    previewText: "",
    previewApiConfigId: null,
    lastVerifiedAt: null,
    createdAt: 1,
    updatedAt: 1,
  }
}

function sample(name: string) {
  return {
    id: name,
    name,
    filePath: `/voices/${name}.wav`,
    createdAt: 1,
    format: "wav" as const,
    mimeType: "audio/wav" as const,
    byteSize: 8,
    encodedSize: 8,
    durationMs: 1000,
    source: "uploaded" as const,
  }
}

test("settings writes stay ordered when an older save is slower", async () => {
  const restoreStorage = installLocalStorage()
  const harness = await importStore("stores/settings-store.ts", "settings-order")
  try {
    const { useSettingsStore } = harness.imported
    useSettingsStore.getState().hydrateFromCore({
      language: "system",
      theme: "system",
      concurrency: 1,
      project: null,
      apiConfigs: [],
      defaultApiConfigId: null,
    })
    useSettingsStore.getState().setTheme("light")
    useSettingsStore.getState().setTheme("dark")
    await finishWrites(harness.events, harness.release)
    assert.deepEqual(harness.events, ["start:light", "end:light", "start:dark", "end:dark"])
    assert.equal((globalThis as { __dwApplied: string }).__dwApplied, "dark")
  } finally {
    harness.hooks.deregister()
    restoreStorage()
  }
})

test("voice design writes stay ordered when an older save is slower", async () => {
  const restoreStorage = installLocalStorage()
  const harness = await importStore("stores/voice-design-store.ts", "design-order")
  try {
    const { useVoiceDesignStore } = harness.imported
    useVoiceDesignStore.getState().hydrateFromCore([])
    useVoiceDesignStore.getState().saveDesign(design("First"))
    useVoiceDesignStore.getState().saveDesign(design("Second"))
    await finishWrites(harness.events, harness.release)
    assert.deepEqual(harness.events, ["start:First", "end:First", "start:Second", "end:Second"])
    assert.equal((globalThis as { __dwApplied: string }).__dwApplied, "Second")
  } finally {
    harness.hooks.deregister()
    restoreStorage()
  }
})

test("voice sample writes stay ordered when an older save is slower", async () => {
  const restoreStorage = installLocalStorage()
  const harness = await importStore("stores/voice-sample-store.ts", "sample-order")
  try {
    const { useVoiceSampleStore } = harness.imported
    useVoiceSampleStore.getState().hydrateFromCore([])
    useVoiceSampleStore.getState().addSample(sample("One"))
    useVoiceSampleStore.getState().addSample(sample("Two"))
    await finishWrites(harness.events, harness.release)
    assert.deepEqual(harness.events, ["start:One", "end:One", "start:One,Two", "end:One,Two"])
    assert.equal((globalThis as { __dwApplied: string }).__dwApplied, "One,Two")
  } finally {
    harness.hooks.deregister()
    restoreStorage()
  }
})
