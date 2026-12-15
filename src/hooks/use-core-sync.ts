import { useEffect } from "react"
import {
  getCoreProject,
  getCoreSettings,
  isTauriRuntime,
  type LegacyFrontendSnapshot,
  listCoreVoiceDesigns,
  listCoreVoiceSamples,
  migrateLegacyStorage,
  subscribeCoreEvents,
} from "@/services/core"
import { useProjectStore } from "@/stores/project-store"
import { useSettingsStore } from "@/stores/settings-store"
import { useVoiceDesignStore } from "@/stores/voice-design-store"
import { useVoiceSampleStore } from "@/stores/voice-sample-store"
import type { Project } from "@/types/project"
import { decodePersistedProject, PROJECT_STORAGE_PREFIX } from "@/utils/project-persistence"

function collectLegacyFrontendSnapshot(): LegacyFrontendSnapshot {
  const settingsState = useSettingsStore.getState()
  const voiceDesigns = useVoiceDesignStore.getState().designs
  const voiceSamples = useVoiceSampleStore.getState().samples
  let defaultProject: Project | null = null
  const namedProjects: Record<string, Project> = {}

  if (typeof localStorage !== "undefined") {
    for (let i = 0; i < localStorage.length; i++) {
      const key = localStorage.key(i)
      if (!key?.startsWith(PROJECT_STORAGE_PREFIX)) continue
      const raw = localStorage.getItem(key)
      if (!raw) continue
      try {
        const decoded = decodePersistedProject(
          raw,
          settingsState.defaultApiConfigId,
          settingsState.apiConfigs,
        )
        const slug = key.slice(PROJECT_STORAGE_PREFIX.length)
        if (slug === "__default__") {
          defaultProject = decoded
        } else if (slug.trim().length > 0) {
          namedProjects[slug] = decoded
        }
      } catch {
        // Ignore malformed legacy project entries.
      }
    }
  }

  return {
    settings: {
      language: settingsState.language,
      theme: settingsState.theme,
      concurrency: settingsState.concurrency,
      project: settingsState.project,
      apiConfigs: settingsState.apiConfigs,
      defaultApiConfigId: settingsState.defaultApiConfigId,
    },
    voiceDesigns,
    voiceSamples,
    defaultProject,
    namedProjects,
  }
}

/**
 * The selected project is not on disk. Show the default dw-core project and
 * point later edits at it. `hydrateFromCore` still ignores a stale target, so
 * switch off the missing name first — but only if it is still the current
 * project. A selection made while the default document was loading is left alone.
 */
export async function recoverMissingCoreProject(
  missingProject: string | null,
  stillActive: () => boolean = () => true,
): Promise<void> {
  useSettingsStore.getState().setProject(null)
  const projectData = await getCoreProject(null)
  if (!stillActive()) return
  const store = useProjectStore.getState()
  if (store.currentProject !== null && store.currentProject === missingProject) {
    store.discardAndLoadProject(null)
  }
  useProjectStore.getState().hydrateFromCore(null, projectData)
}

/**
 * Bootstraps bidirectional synchronization between the React stores and the
 * Rust `dw-core` JSON storage, including one-time legacy `localStorage`
 * migration and real-time event subscription for external `draft-whisper-mcp` calls.
 */
export function useCoreSync(onProjectsListUpdated: () => Promise<string[] | undefined>): void {
  useEffect(() => {
    if (!isTauriRuntime()) return

    let disposed = false
    let unlisten: (() => void) | null = null

    const hydrateAll = async () => {
      // 1. One-time idempotent migration from legacy localStorage to JSON files.
      //    Isolate failures so an unexpected legacy entry never blocks normal hydration.
      try {
        const snapshot = collectLegacyFrontendSnapshot()
        await migrateLegacyStorage(snapshot)
      } catch (error) {
        console.error("Failed legacy localStorage migration (continuing with dw-core):", error)
      }

      try {
        // 2. Hydrate authoritative state from dw-core JSON store.
        const [settings, designs, samples] = await Promise.all([
          getCoreSettings(),
          listCoreVoiceDesigns(),
          listCoreVoiceSamples(),
        ])
        if (disposed) return

        useSettingsStore.getState().hydrateFromCore(settings)
        useVoiceDesignStore.getState().hydrateFromCore(designs)
        useVoiceSampleStore.getState().hydrateFromCore(samples)
        await useSettingsStore.getState().loadAllApiKeys()

        const activeProjectName = settings.project ?? null
        let projectData: Project
        try {
          projectData = await getCoreProject(activeProjectName)
        } catch {
          // The saved project is gone. CLI and MCP deletes do not clear
          // settings.project, and startup has already loaded that name.
          if (disposed) return
          await recoverMissingCoreProject(activeProjectName, () => !disposed)
          if (disposed) return
          await onProjectsListUpdated()
          return
        }
        if (disposed) return
        useProjectStore.getState().hydrateFromCore(activeProjectName, projectData)
        await onProjectsListUpdated()
      } catch (error) {
        console.error("Failed to hydrate state from dw-core:", error)
      }
    }

    const setupSubscription = async () => {
      const stop = await subscribeCoreEvents((event) => {
        if (disposed) return
        switch (event.type) {
          case "project-updated": {
            const state = useProjectStore.getState()
            const currentProject = state.currentProject
            if (event.project === currentProject && event.revision > (state.revision ?? 0)) {
              void getCoreProject(currentProject)
                .then((data) => {
                  if (!disposed) {
                    useProjectStore.getState().applyRemoteProject(currentProject, data)
                  }
                })
                .catch((err) => console.error("Failed to reload updated project:", err))
            }
            break
          }
          case "projects-list-updated": {
            void Promise.resolve(onProjectsListUpdated()).then((list) => {
              if (disposed || !Array.isArray(list)) return
              const current = useProjectStore.getState().currentProject
              if (current !== null && !list.includes(current)) {
                useSettingsStore.getState().setProject(null)
                useProjectStore.getState().discardAndLoadProject(null)
                void getCoreProject(null)
                  .then((data) => {
                    if (!disposed) {
                      useProjectStore.getState().hydrateFromCore(null, data)
                    }
                  })
                  .catch((err) => console.error("Failed to load default project:", err))
              }
            })
            break
          }
          case "settings-updated": {
            void getCoreSettings()
              .then((settings) => {
                if (!disposed) {
                  useSettingsStore.getState().hydrateFromCore(settings)
                  void useSettingsStore.getState().loadAllApiKeys()
                }
              })
              .catch((err) => console.error("Failed to reload updated settings:", err))
            break
          }
          case "voice-resources-updated": {
            void Promise.all([listCoreVoiceDesigns(), listCoreVoiceSamples()])
              .then(([designs, samples]) => {
                if (!disposed) {
                  useVoiceDesignStore.getState().hydrateFromCore(designs)
                  useVoiceSampleStore.getState().hydrateFromCore(samples)
                }
              })
              .catch((err) => console.error("Failed to reload updated voice resources:", err))
            break
          }
          case "generation-progress": {
            useProjectStore
              .getState()
              .applyGenerationProgress(
                event.project,
                event.sentence_id,
                event.status,
                event.audio_path,
                event.error_message,
              )
            break
          }
        }
      })

      if (disposed) {
        stop()
      } else {
        unlisten = stop
      }
    }

    void hydrateAll()
    void setupSubscription()

    return () => {
      disposed = true
      unlisten?.()
    }
  }, [onProjectsListUpdated])
}
