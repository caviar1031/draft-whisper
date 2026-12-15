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
}
export function getCoreProject() { return Promise.reject(new Error("not used")) }
export function clearCoreVoiceSampleReferences() { return Promise.resolve() }
export function clearCoreVoiceResourceReferences() { return Promise.resolve() }
export function countCoreApiConfigReferences() { return Promise.resolve(0) }
export function reassignCoreApiConfigReferences() { return Promise.resolve() }`,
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
    await new Promise((resolve) => setTimeout(resolve, 20))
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

test("debounced saves are ordered and do not overwrite an MCP audio version", async () => {
  const records = new Map<string, string>()
  const previousStorage = Object.getOwnPropertyDescriptor(globalThis, "localStorage")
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
  const writes: Array<{ text: string; audio: string | null; revision: number }> = []
  let releaseFirst: () => void = () => {}
  const firstGate = new Promise<void>((resolve) => {
    releaseFirst = resolve
  })
  const settings = { project: "Episode", apiConfigs: [], defaultApiConfigId: null }
  const settingsModule = `data:text/javascript,${encodeURIComponent(
    `export const useSettingsStore = { getState: () => (${JSON.stringify(settings)}) }`,
  )}`
  const coreModule = `data:text/javascript,${encodeURIComponent(
    `export function isTauriRuntime() { return true }
export function saveCoreProject(_name, project) {
  const text = project.sentences[0]?.text ?? ""
  const audio = project.sentences.find((sentence) => sentence.id === "002")?.audioPath ?? null
  const run = async () => {
    if (globalThis.__dwSaveCount === 0) await globalThis.__dwFirstGate
    globalThis.__dwSaveCount += 1
    globalThis.__dwWrites.push({ text, audio, revision: project.revision })
    return { ...project, revision: project.revision + 1, updatedAt: project.revision + 1 }
  }
  return run()
}
export function getCoreProject() { return Promise.reject(new Error("not used")) }
export function clearCoreVoiceSampleReferences() { return Promise.resolve() }
export function clearCoreVoiceResourceReferences() { return Promise.resolve() }
export function countCoreApiConfigReferences() { return Promise.resolve(0) }
export function reassignCoreApiConfigReferences() { return Promise.resolve() }`,
  )}`
  Object.assign(globalThis, {
    __dwWrites: writes,
    __dwSaveCount: 0,
    __dwFirstGate: firstGate,
  })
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
    url.searchParams.set("case", "revision-order")
    const { flushCurrentProject, useProjectStore } = await import(url.href)
    const base = {
      ...createDefaultProject(),
      revision: 1,
      updatedAt: 1,
      sentences: [
        {
          id: "001",
          text: "Hello",
          styleInstruction: "",
          status: "pending",
          audioPath: null,
          audioHistory: [],
          duration: null,
        },
        {
          id: "002",
          text: "World",
          styleInstruction: "",
          status: "pending",
          audioPath: null,
          audioHistory: [],
          duration: null,
        },
      ],
    }
    useProjectStore.getState().hydrateFromCore("Episode", base)
    useProjectStore.getState().updateSentence("001", { text: "Hello first" })
    const firstSave = flushCurrentProject()
    useProjectStore.getState().updateSentence("001", { text: "Hello second" })
    const secondSave = flushCurrentProject()
    releaseFirst()
    await Promise.all([firstSave, secondSave])
    assert.deepEqual(
      writes.map((write) => write.text),
      ["Hello first", "Hello second"],
    )
    assert.deepEqual(
      writes.map((write) => write.revision),
      [1, 2],
    )

    const withAudio = {
      ...base,
      revision: 3,
      updatedAt: 3,
      sentences: [
        base.sentences[0],
        {
          ...base.sentences[1],
          status: "completed",
          audioPath: "/audio/mcp.wav",
          audioHistory: [{ audioPath: "/audio/mcp.wav", createdAt: 3 }],
        },
      ],
    }
    useProjectStore.getState().updateSentence("001", { text: "Hello local" })
    useProjectStore.getState().applyRemoteProject("Episode", withAudio)
    await new Promise((resolve) => setTimeout(resolve, 350))
    await flushCurrentProject()
    const last = writes.at(-1)
    assert.equal(last?.audio, "/audio/mcp.wav")
    assert.equal(useProjectStore.getState().sentences[1]?.audioPath, "/audio/mcp.wav")
    assert.equal(useProjectStore.getState().sentences[0]?.text, "Hello local")
  } finally {
    hooks.deregister()
    if (previousStorage) Object.defineProperty(globalThis, "localStorage", previousStorage)
    else Reflect.deleteProperty(globalThis, "localStorage")
    Reflect.deleteProperty(globalThis, "__dwWrites")
    Reflect.deleteProperty(globalThis, "__dwSaveCount")
    Reflect.deleteProperty(globalThis, "__dwFirstGate")
  }
})

test("queued local saves do not commit an older script at a newer remote revision", async () => {
  const records = new Map<string, string>()
  const previousStorage = Object.getOwnPropertyDescriptor(globalThis, "localStorage")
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
  const writes: Array<{ text: string; audio: string | null; revision: number }> = []
  const settings = { project: "Episode", apiConfigs: [], defaultApiConfigId: null }
  const settingsModule = `data:text/javascript,${encodeURIComponent(
    `export const useSettingsStore = { getState: () => (${JSON.stringify(settings)}) }`,
  )}`
  const coreModule = `data:text/javascript,${encodeURIComponent(
    `export function isTauriRuntime() { return true }
export function saveCoreProject(_name, project) {
  const text = project.sentences[0]?.text ?? ""
  const audio = project.sentences.find((sentence) => sentence.id === "002")?.audioPath ?? null
  const server = globalThis.__dwServer
  globalThis.__dwWrites.push({ text, audio, revision: project.revision })
  if (project.revision !== server.revision) {
    return Promise.reject(new Error(
      "Project revision conflict: expected " + project.revision + ", found " + server.revision
    ))
  }
  const previousAudio = server.sentences.find((sentence) => sentence.id === "002")?.audioPath ?? null
  if (previousAudio && previousAudio !== audio) globalThis.__dwAudioDeleted = true
  const saved = JSON.parse(JSON.stringify(project))
  saved.revision = project.revision + 1
  saved.updatedAt = project.revision + 1
  globalThis.__dwServer = saved
  return Promise.resolve(JSON.parse(JSON.stringify(saved)))
}
export function getCoreProject() {
  return Promise.resolve(JSON.parse(JSON.stringify(globalThis.__dwServer)))
}
export function clearCoreVoiceSampleReferences() { return Promise.resolve() }
export function clearCoreVoiceResourceReferences() { return Promise.resolve() }
export function countCoreApiConfigReferences() { return Promise.resolve(0) }
export function reassignCoreApiConfigReferences() { return Promise.resolve() }`,
  )}`
  Object.assign(globalThis, {
    __dwWrites: writes,
    __dwAudioDeleted: false,
    __dwServer: null,
  })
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
    url.searchParams.set("case", "remote-while-queued")
    const { flushCurrentProject, useProjectStore } = await import(url.href)
    const sentence = (id: string, text: string, audioPath: string | null, createdAt: number) => ({
      id,
      text,
      styleInstruction: "",
      status: audioPath ? "completed" : "pending",
      audioPath,
      audioHistory: audioPath ? [{ audioPath, createdAt }] : [],
      duration: null,
    })
    const base = {
      ...createDefaultProject(),
      revision: 7,
      updatedAt: 7,
      sentences: [sentence("001", "Hello", null, 0), sentence("002", "World", null, 0)],
    }
    const withAudio = {
      ...base,
      revision: 8,
      updatedAt: 8,
      sentences: [sentence("001", "Hello", null, 0), sentence("002", "World", "/audio/mcp.wav", 8)],
    }
    ;(globalThis as { __dwServer: unknown }).__dwServer = withAudio
    useProjectStore.getState().hydrateFromCore("Episode", base)
    useProjectStore.getState().updateSentence("001", { text: "Hello first" })
    flushCurrentProject()
    useProjectStore.getState().updateSentence("001", { text: "Hello second" })
    const queued = flushCurrentProject()
    // The dw-core document moved to revision 8 while both local snapshots were
    // still queued. Those snapshots must not be accepted in place of it.
    useProjectStore.getState().applyRemoteProject("Episode", withAudio)
    await queued
    await flushCurrentProject()

    const server = (
      globalThis as {
        __dwServer: {
          revision: number
          sentences: Array<{ text: string; audioPath: string | null }>
        }
      }
    ).__dwServer
    assert.equal((globalThis as { __dwAudioDeleted: boolean }).__dwAudioDeleted, false)
    assert.equal(server.sentences[1]?.audioPath, "/audio/mcp.wav")
    assert.equal(server.sentences[0]?.text, "Hello second")
    assert.equal(
      writes.some((write) => write.revision >= 8 && write.audio !== "/audio/mcp.wav"),
      false,
    )
    assert.equal(useProjectStore.getState().sentences[1]?.audioPath, "/audio/mcp.wav")
    assert.equal(useProjectStore.getState().sentences[0]?.text, "Hello second")
  } finally {
    hooks.deregister()
    if (previousStorage) Object.defineProperty(globalThis, "localStorage", previousStorage)
    else Reflect.deleteProperty(globalThis, "localStorage")
    Reflect.deleteProperty(globalThis, "__dwWrites")
    Reflect.deleteProperty(globalThis, "__dwAudioDeleted")
    Reflect.deleteProperty(globalThis, "__dwServer")
  }
})
