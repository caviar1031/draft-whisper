import assert from "node:assert/strict"
import { registerHooks } from "node:module"
import path from "node:path"
import test from "node:test"
import { pathToFileURL } from "node:url"
import { createDefaultProject, projectStorageKey } from "../src/utils/project-persistence.ts"

const sourceRoot = path.resolve(import.meta.dirname, "../src")

for (const selectedProject of [null, "Saved project"]) {
  test(`startup preserves saved default and named projects (${selectedProject ?? "default"})`, async () => {
    const saved = {
      ...createDefaultProject(),
      sentences: [
        {
          id: "saved-sentence",
          text: "Keep this script after restarting",
          status: "completed",
          audioPath: "/audio/current.wav",
          audioHistory: [{ audioPath: "/audio/current.wav", createdAt: 1 }],
          duration: 2,
        },
      ],
    }
    const records = new Map([
      [projectStorageKey(null), JSON.stringify(saved)],
      [projectStorageKey("Saved project"), JSON.stringify(saved)],
    ])
    const previousStorage = Object.getOwnPropertyDescriptor(globalThis, "localStorage")
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        getItem: (key: string) => records.get(key) ?? null,
        setItem: (key: string, value: string) => records.set(key, value),
        removeItem: (key: string) => records.delete(key),
      },
    })
    const settings = { project: selectedProject, apiConfigs: [], defaultApiConfigId: null }
    const settingsModule = `data:text/javascript,${encodeURIComponent(
      `export const useSettingsStore = { getState: () => (${JSON.stringify(settings)}) }`,
    )}`
    const hooks = registerHooks({
      resolve(specifier, context, nextResolve) {
        if (specifier === "@/stores/settings-store") {
          return { url: settingsModule, shortCircuit: true }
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
    try {
      const url = pathToFileURL(path.join(sourceRoot, "stores/project-store.ts"))
      url.searchParams.set("startup", selectedProject ?? "default")
      const { useProjectStore } = await import(url.href)
      useProjectStore.getState().loadProject(selectedProject)
      assert.deepEqual(
        useProjectStore.getState().sentences,
        saved.sentences.map((sentence) => ({
          ...sentence,
          styleInstruction: "",
        })),
      )
      for (const key of [projectStorageKey(null), projectStorageKey("Saved project")]) {
        assert.equal(JSON.parse(records.get(key)!).sentences[0].text, saved.sentences[0].text)
      }
      useProjectStore
        .getState()
        .updateSentence("saved-sentence", { text: "Saved before switching" })
      useProjectStore.getState().loadProject(selectedProject === null ? "Saved project" : null)
      assert.equal(
        JSON.parse(records.get(projectStorageKey(selectedProject))!).sentences[0].text,
        "Saved before switching",
      )
    } finally {
      hooks.deregister()
      if (previousStorage) Object.defineProperty(globalThis, "localStorage", previousStorage)
      else Reflect.deleteProperty(globalThis, "localStorage")
    }
  })
}

test("opening the app does not write the localStorage project over dw-core", async () => {
  const offlineDefault = {
    ...createDefaultProject(),
    sentences: [
      {
        id: "default-sentence",
        text: "Default copy from the last time the app was open",
        styleInstruction: "",
        status: "completed",
        audioPath: null,
        audioHistory: [],
        duration: null,
      },
    ],
  }
  const offlineEpisode = {
    ...createDefaultProject(),
    sentences: [
      {
        id: "episode-sentence",
        text: "Episode copy from the last time the app was open",
        styleInstruction: "",
        status: "completed",
        audioPath: null,
        audioHistory: [],
        duration: null,
      },
    ],
  }
  const changedWhileClosed = {
    ...offlineEpisode,
    sentences: [
      {
        ...offlineEpisode.sentences[0],
        text: "Changed by an agent while the app was closed",
      },
    ],
  }
  const records = new Map<string, string>([
    [projectStorageKey(null), JSON.stringify(offlineDefault)],
    [projectStorageKey("Episode"), JSON.stringify(offlineEpisode)],
  ])
  const previousStorage = Object.getOwnPropertyDescriptor(globalThis, "localStorage")
  const writesKey = "__dwStartupCoreWrites"
  const previousWrites = Object.getOwnPropertyDescriptor(globalThis, writesKey)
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
  Object.defineProperty(globalThis, writesKey, {
    configurable: true,
    writable: true,
    value: [] as Array<{ projectName: string | null; text: string | null }>,
  })
  const settings = { project: null, apiConfigs: [], defaultApiConfigId: null }
  const settingsModule = `data:text/javascript,${encodeURIComponent(
    `export const useSettingsStore = { getState: () => (${JSON.stringify(settings)}) }`,
  )}`
  const coreModule = `data:text/javascript,${encodeURIComponent(
    `export function isTauriRuntime() { return true }
export function saveCoreProject(projectName, project) {
  const text = project?.sentences?.[0]?.text ?? null
  globalThis.${writesKey}.push({ projectName, text })
  return Promise.resolve(project)
}`,
  )}`
  const hooks = registerHooks({
    resolve(specifier, context, nextResolve) {
      if (specifier === "@/stores/settings-store") {
        return { url: settingsModule, shortCircuit: true }
      }
      if (specifier === "@/services/core") {
        return { url: coreModule, shortCircuit: true }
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
  try {
    const url = pathToFileURL(path.join(sourceRoot, "stores/project-store.ts"))
    url.searchParams.set("startup", "core-overwrite")
    const { useProjectStore } = await import(url.href)
    const writes = () =>
      (globalThis as Record<string, Array<{ projectName: string | null; text: string | null }>>)[
        writesKey
      ]

    // App mounts and reloads the saved project before useCoreSync reads dw-core.
    useProjectStore.getState().loadProject("Episode")
    assert.deepEqual(writes(), [])

    useProjectStore.getState().updateSentence("episode-sentence", {
      text: "Typed before hydration",
    })
    useProjectStore.getState().hydrateFromCore("Episode", changedWhileClosed)
    await new Promise((resolve) => setTimeout(resolve, 350))
    assert.deepEqual(writes(), [])
    assert.equal(
      useProjectStore.getState().sentences[0]?.text,
      changedWhileClosed.sentences[0].text,
    )
    assert.equal(
      JSON.parse(records.get(projectStorageKey("Episode"))!).sentences[0].text,
      changedWhileClosed.sentences[0].text,
    )
    assert.equal(
      JSON.parse(records.get(projectStorageKey(null))!).sentences[0].text,
      offlineDefault.sentences[0].text,
    )

    useProjectStore.getState().updateSentence("episode-sentence", { text: "Edited after open" })
    useProjectStore.getState().loadProject(null)
    assert.deepEqual(writes(), [{ projectName: "Episode", text: "Edited after open" }])
    assert.equal(
      JSON.parse(records.get(projectStorageKey("Episode"))!).sentences[0].text,
      "Edited after open",
    )
    assert.equal(useProjectStore.getState().sentences[0]?.text, offlineDefault.sentences[0].text)
  } finally {
    hooks.deregister()
    if (previousStorage) Object.defineProperty(globalThis, "localStorage", previousStorage)
    else Reflect.deleteProperty(globalThis, "localStorage")
    if (previousWrites) Object.defineProperty(globalThis, writesKey, previousWrites)
    else Reflect.deleteProperty(globalThis, writesKey)
  }
})
