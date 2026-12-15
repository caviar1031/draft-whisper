import { create } from "zustand"
import { cleanupAudioFiles, invalidateAudioUrl, revokeAllAudioUrls } from "@/services/audio"
import {
  clearCoreVoiceResourceReferences,
  clearCoreVoiceSampleReferences,
  countCoreApiConfigReferences,
  getCoreProject,
  isTauriRuntime,
  reassignCoreApiConfigReferences,
  saveCoreProject,
} from "@/services/core"
import { useSettingsStore } from "@/stores/settings-store"
import type { Project } from "@/types/project"
import type { Sentence, SentenceStatus } from "@/types/sentence"
import type { AudioFormat, TtsMode } from "@/types/tts"
import {
  loadProjectFromStorage,
  projectStorageKey,
  resolveVoiceForApiConfig,
  saveProjectToStorage,
} from "@/utils/project-persistence"
import {
  isProjectRevisionConflict,
  mergeProjectRevision,
  sameProjectContent,
} from "@/utils/project-revision"
import { resolveAudioFormat } from "@/utils/provider-catalog"

function audioPaths(sentences: Sentence[]): Set<string> {
  const paths = new Set<string>()
  for (const sentence of sentences) {
    if (sentence.audioPath) paths.add(sentence.audioPath)
    for (const version of sentence.audioHistory) paths.add(version.audioPath)
  }
  return paths
}

function deleteUnreferencedAudio(previous: Sentence[], next: Sentence[]): void {
  const retained = audioPaths(next)
  const removed = [...audioPaths(previous)].filter((path) => !retained.has(path))
  if (removed.length > 0) cleanupAudioFiles(removed)
}

export interface ProjectState extends Project {
  currentProject: string | null
  setApiConfigId: (apiConfigId: string | null) => void
  setMode: (mode: TtsMode) => void
  setOutputFormat: (format: AudioFormat) => void
  setVoice: (voice: string) => void
  setVoiceDesignId: (id: string | null) => void
  setVoiceDesignPrompt: (prompt: string) => void
  setVoiceCloneSampleId: (id: string | null) => void
  setVoiceClonePath: (path: string | null) => void
  setPerformancePrompt: (prompt: string) => void
  setSentences: (sentences: Sentence[]) => void
  updateSentence: (id: string, updates: Partial<Sentence>) => void
  addSentence: (sentence: Sentence) => void
  removeSentence: (id: string) => void
  switchAudioVersion: (id: string, historyIndex: number) => void
  /** 切换项目：先保存当前，再加载目标 */
  loadProject: (project: string | null) => void
  /** 切换项目且放弃当前未落盘的改动（用于删除当前项目） */
  discardAndLoadProject: (project: string | null) => void
  /** 从后端 Core 静默水合项目数据（不触发回写） */
  hydrateFromCore: (project: string | null, data: Project) => void
  /** 把外部更新合并进未保存的本地编辑，避免整份快照覆盖。 */
  applyRemoteProject: (project: string | null, data: Project) => void
  /** 响应外部 MCP 的实时单句生成进度推送 */
  applyGenerationProgress: (
    project: string | null,
    sentenceId: string,
    status: SentenceStatus,
    audioPath: string | null,
    errorMessage: string | null,
  ) => void
}

// Hydrate before any save or project switch can overwrite persisted content.
const initialSettings = useSettingsStore.getState()
const initialDefault = loadProjectFromStorage(
  initialSettings.project,
  initialSettings.defaultApiConfigId,
  initialSettings.apiConfigs,
)

export const useProjectStore = create<ProjectState>((set, get) => ({
  currentProject: initialSettings.project,
  apiConfigId: initialDefault.apiConfigId,
  mode: initialDefault.mode,
  outputFormat: initialDefault.outputFormat,
  voiceConfigs: initialDefault.voiceConfigs,
  sentences: initialDefault.sentences,
  revision: initialDefault.revision,
  updatedAt: initialDefault.updatedAt,

  setApiConfigId: (apiConfigId) => {
    const apiConfigs = useSettingsStore.getState().apiConfigs
    set((state) => ({
      apiConfigId,
      outputFormat: resolveAudioFormat(
        apiConfigs.find((config) => config.id === apiConfigId),
        state.mode,
        state.outputFormat,
      ),
      voiceConfigs: {
        ...state.voiceConfigs,
        basic: {
          ...state.voiceConfigs.basic,
          voice: resolveVoiceForApiConfig(apiConfigId, state.voiceConfigs.basic.voice, apiConfigs),
        },
      },
    }))
    saveCurrentProject(get())
  },
  setMode: (mode) => {
    const apiConfigs = useSettingsStore.getState().apiConfigs
    set((state) => ({
      mode,
      outputFormat: resolveAudioFormat(
        apiConfigs.find((config) => config.id === state.apiConfigId),
        mode,
        state.outputFormat,
      ),
    }))
    saveCurrentProject(get())
  },
  setOutputFormat: (outputFormat) => {
    set({ outputFormat })
    saveCurrentProject(get())
  },
  setVoice: (voice) => {
    set((state) => ({
      voiceConfigs: {
        ...state.voiceConfigs,
        basic: {
          ...state.voiceConfigs.basic,
          voice,
        },
      },
    }))
    saveCurrentProject(get())
  },
  setVoiceDesignId: (presetId) => {
    set((state) => ({
      voiceConfigs: {
        ...state.voiceConfigs,
        "voice-design": {
          ...state.voiceConfigs["voice-design"],
          presetId,
        },
      },
    }))
    saveCurrentProject(get())
  },
  setVoiceDesignPrompt: (prompt) => {
    set((state) => ({
      voiceConfigs: {
        ...state.voiceConfigs,
        "voice-design": {
          ...state.voiceConfigs["voice-design"],
          prompt,
        },
      },
    }))
    saveCurrentProject(get())
  },
  setVoiceCloneSampleId: (sampleId) => {
    set((state) => ({
      voiceConfigs: {
        ...state.voiceConfigs,
        "voice-clone": {
          ...state.voiceConfigs["voice-clone"],
          sampleId,
        },
      },
    }))
    saveCurrentProject(get())
  },
  setVoiceClonePath: (samplePath) => {
    set((state) => ({
      voiceConfigs: {
        ...state.voiceConfigs,
        "voice-clone": {
          ...state.voiceConfigs["voice-clone"],
          samplePath,
        },
      },
    }))
    saveCurrentProject(get())
  },
  setPerformancePrompt: (prompt) => {
    set((state) => {
      const mode = state.mode
      if (mode === "voice-design") return state
      if (mode === "voice-clone") {
        return {
          voiceConfigs: {
            ...state.voiceConfigs,
            "voice-clone": {
              ...state.voiceConfigs["voice-clone"],
              performancePrompt: prompt,
            },
          },
        }
      }
      return {
        voiceConfigs: {
          ...state.voiceConfigs,
          basic: {
            ...state.voiceConfigs.basic,
            performancePrompt: prompt,
          },
        },
      }
    })
    saveCurrentProject(get())
  },
  setSentences: (sentences) => {
    deleteUnreferencedAudio(get().sentences, sentences)
    set({ sentences })
    saveCurrentProject(get())
  },
  updateSentence: (id, updates) => {
    set((state) => ({
      sentences: state.sentences.map((s) => (s.id === id ? { ...s, ...updates } : s)),
    }))
    saveCurrentProject(get())
  },
  addSentence: (sentence) => {
    set((state) => ({
      sentences: [...state.sentences, sentence],
    }))
    saveCurrentProject(get())
  },
  removeSentence: (id) => {
    const sentence = get().sentences.find((s) => s.id === id)
    if (sentence) {
      const paths = [...audioPaths([sentence])]
      for (const path of paths) invalidateAudioUrl(path)
      cleanupAudioFiles(paths)
    }
    set((state) => ({
      sentences: state.sentences.filter((s) => s.id !== id),
    }))
    saveCurrentProject(get())
  },
  switchAudioVersion: (id, historyIndex) => {
    set((state) => ({
      sentences: state.sentences.map((s) => {
        if (s.id !== id) return s
        const version = s.audioHistory[historyIndex]
        if (!version) return s
        return { ...s, audioPath: version.audioPath, duration: null }
      }),
    }))
    saveCurrentProject(get())
  },
  loadProject: (project) => {
    const state = get()
    // 先保存当前项目
    flushAndSave(state)
    // 切换项目时清理所有 Blob URL 缓存与旧项目的合并基线。
    // 不要沿用上一个项目的链式修订号，否则下一笔保存会盖错版本。
    forgetChainedRevision()
    clearAcknowledged()
    revokeAllAudioUrls()
    // 加载目标项目
    const { defaultApiConfigId, apiConfigs } = useSettingsStore.getState()
    const data = loadProjectFromStorage(project, defaultApiConfigId, apiConfigs)
    set({
      currentProject: project,
      apiConfigId: data.apiConfigId,
      mode: data.mode,
      outputFormat: data.outputFormat,
      voiceConfigs: data.voiceConfigs,
      sentences: data.sentences,
      revision: data.revision,
      updatedAt: data.updatedAt,
    })
  },
  discardAndLoadProject: (project) => {
    clearPendingSave()
    forgetChainedRevision()
    clearAcknowledged()
    revokeAllAudioUrls()
    const { defaultApiConfigId, apiConfigs } = useSettingsStore.getState()
    const data = loadProjectFromStorage(project, defaultApiConfigId, apiConfigs)
    set({
      currentProject: project,
      apiConfigId: data.apiConfigId,
      mode: data.mode,
      outputFormat: data.outputFormat,
      voiceConfigs: data.voiceConfigs,
      sentences: data.sentences,
      revision: data.revision,
      updatedAt: data.updatedAt,
    })
  },
  hydrateFromCore: (project, data) => {
    if (get().currentProject !== project) return
    acceptRemoteDocument()
    coreHydrated = true
    clearPendingSave()
    const next = projectFields(data)
    set({ currentProject: project, ...next })
    saveProjectToStorage(project, projectToSave(get()))
    rememberAcknowledged(projectToSave(get()))
  },
  applyRemoteProject: (project, data) => {
    if (get().currentProject !== project) return
    acceptRemoteDocument()
    const remote = projectFields(data)
    const local = projectToSave(get())
    const base = acknowledged
    if (!base || sameProjectContent(local, base)) {
      clearPendingSave()
      set({ currentProject: project, ...remote })
      const stored = projectToSave(get())
      saveProjectToStorage(project, stored)
      rememberAcknowledged(stored)
      return
    }
    const merged = mergeProjectRevision(base, local, { ...local, ...remote })
    set({ currentProject: project, ...projectFields(merged) })
    const stored = projectToSave(get())
    saveProjectToStorage(project, stored)
    rememberAcknowledged({ ...local, ...remote })
    if (!sameProjectContent(stored, remote)) saveCurrentProject(get())
  },
  applyGenerationProgress: (project, sentenceId, status, audioPath, errorMessage) => {
    if (get().currentProject !== project) return
    set((state) => ({
      sentences: state.sentences.map((s) =>
        s.id === sentenceId
          ? {
              ...s,
              status,
              audioPath: audioPath ?? s.audioPath,
              errorMessage: errorMessage ?? undefined,
            }
          : s,
      ),
    }))
  },
}))

function projectFields(data: Project) {
  return {
    apiConfigId: data.apiConfigId,
    mode: data.mode,
    outputFormat: data.outputFormat,
    voiceConfigs: data.voiceConfigs,
    sentences: data.sentences,
    revision: data.revision ?? 0,
    updatedAt: data.updatedAt ?? 0,
  }
}

function projectToSave(state: ProjectState): Project {
  return projectFields(state)
}

/**
 * dw-core JSON is shared with `dw` CLI / MCP. Writes wait until the first
 * hydration so startup cannot put the older localStorage copy back, and each
 * save sends the revision it was based on.
 */
let coreHydrated = false
let acknowledged: Project | null = null
let saveChain: Promise<void> = Promise.resolve()
let saveTimer: ReturnType<typeof setTimeout> | null = null
/**
 * Revision produced by this save queue. Consecutive local saves stamp it so
 * the next body is based on the write that just landed. It is not the store
 * revision: `applyRemoteProject` also moves that, and copying it onto an
 * older snapshot makes `save_project` accept a body that drops audio.
 */
let chainedRevision: number | null = null
let saveGeneration = 0

function acceptRemoteDocument(): void {
  saveGeneration += 1
  chainedRevision = null
}

function forgetChainedRevision(): void {
  chainedRevision = null
}

function rememberAcknowledged(project: Project): void {
  acknowledged = project
}

function clearAcknowledged(): void {
  acknowledged = null
}

function clearPendingSave(): void {
  if (saveTimer) {
    clearTimeout(saveTimer)
    saveTimer = null
  }
}

function enqueueCoreSave(projectName: string | null, snapshot: Project): void {
  if (!coreHydrated || !isTauriRuntime()) return
  const generation = saveGeneration
  saveChain = saveChain
    .catch(() => {})
    .then(async () => {
      const latest = useProjectStore.getState()
      const stillCurrent = latest.currentProject === projectName
      // This snapshot was taken before a dw-core update replaced the document.
      // Do not send it: the update's revision would make the stale body win
      // and delete audio the snapshot no longer lists.
      if (stillCurrent && generation !== saveGeneration) return
      const revision =
        stillCurrent && chainedRevision !== null ? chainedRevision : snapshot.revision
      const toSave = { ...snapshot, revision }
      try {
        const saved = await saveCoreProject(projectName, toSave)
        if (generation !== saveGeneration) return
        const after = useProjectStore.getState()
        if (after.currentProject !== projectName) return
        const savedRevision = saved.revision ?? toSave.revision + 1
        const savedAt = saved.updatedAt ?? toSave.updatedAt
        chainedRevision = savedRevision
        rememberAcknowledged({ ...toSave, revision: savedRevision, updatedAt: savedAt })
        useProjectStore.setState({ revision: savedRevision, updatedAt: savedAt })
      } catch (error) {
        if (!isProjectRevisionConflict(error)) {
          console.error("Failed to persist project to dw-core:", error)
          return
        }
        try {
          const remote = await getCoreProject(projectName)
          useProjectStore.getState().applyRemoteProject(projectName, remote)
        } catch (reloadError) {
          console.error("Failed to reload project after a revision conflict:", reloadError)
        }
      }
    })
}

function persistProject(state: ProjectState): void {
  const snapshot = projectToSave(state)
  saveProjectToStorage(state.currentProject, snapshot)
  enqueueCoreSave(state.currentProject, snapshot)
}

/** 保存当前项目（debounced，300ms）。到点时读取最新状态，而不是排队时的快照。 */
function saveCurrentProject(_state: ProjectState): void {
  clearPendingSave()
  const scheduledBeforeHydration = !coreHydrated
  saveTimer = setTimeout(() => {
    saveTimer = null
    if (scheduledBeforeHydration || !coreHydrated) return
    persistProject(useProjectStore.getState())
  }, 300)
}

/** 立即保存（取消 debounce，用于项目切换等关键场景） */
function flushAndSave(state: ProjectState): void {
  clearPendingSave()
  if (!coreHydrated) {
    saveProjectToStorage(state.currentProject, projectToSave(state))
    return
  }
  persistProject(state)
}

/**
 * 立即保存当前项目（供外部调用，如窗口关闭前）。
 * localStorage 同步写入；dw-core 保存进入串行队列并返回该队列。
 */
export function flushCurrentProject(): Promise<void> {
  flushAndSave(useProjectStore.getState())
  return saveChain
}

/** 删除某个项目在 localStorage 中的元数据。 */
export function deleteStoredProject(project: string): void {
  if (typeof localStorage === "undefined") return
  localStorage.removeItem(projectStorageKey(project))
}

/** 清除当前项目和所有 dw-core 项目对已删除声音样本的引用。 */
export async function clearVoiceSampleReferences(filePath: string): Promise<void> {
  const current = useProjectStore.getState()
  if (current.voiceConfigs["voice-clone"].samplePath === filePath) {
    current.setVoiceClonePath(null)
  }
  if (!isTauriRuntime()) return
  await clearCoreVoiceSampleReferences(filePath)
}

export async function clearVoiceResourceReferences(
  kind: "design" | "clone",
  resourceId: string,
  fallbackPath?: string,
): Promise<void> {
  const current = useProjectStore.getState()
  if (kind === "design" && current.voiceConfigs["voice-design"].presetId === resourceId) {
    current.setVoiceDesignId(null)
    current.setVoiceDesignPrompt("")
  }
  if (
    kind === "clone" &&
    (current.voiceConfigs["voice-clone"].sampleId === resourceId ||
      current.voiceConfigs["voice-clone"].samplePath === fallbackPath)
  ) {
    current.setVoiceCloneSampleId(null)
    current.setVoiceClonePath(null)
  }
  if (!isTauriRuntime()) return
  await clearCoreVoiceResourceReferences(kind, resourceId, fallbackPath)
}

export async function countApiConfigReferences(configId: string): Promise<number> {
  if (!isTauriRuntime()) return 0
  return countCoreApiConfigReferences(configId)
}

export async function reassignApiConfigReferences(
  deletedConfigId: string,
  replacementConfigId: string | null,
): Promise<void> {
  const current = useProjectStore.getState()
  if (current.apiConfigId === deletedConfigId) current.setApiConfigId(replacementConfigId)
  if (!isTauriRuntime()) return
  await reassignCoreApiConfigReferences(deletedConfigId, replacementConfigId)
}
