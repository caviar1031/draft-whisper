import { create } from "zustand"
import { persist } from "zustand/middleware"
import { isTauriRuntime, saveCoreSettings } from "@/services/core"
import { deleteApiKey, loadApiKey, migrateLegacyApiKey, saveApiKey } from "@/services/credentials"
import type { ApiConfig } from "@/types/api-config"
import type { LanguagePreference, Settings, ThemePreference } from "@/types/settings"
import { createCoreWriteQueue } from "@/utils/core-write-queue"
import { createApiConfig } from "@/utils/provider-catalog"
import {
  createDefaultSettings,
  LEGACY_API_CONFIG_ID,
  migratePersistedSettings,
  normalizeConcurrency,
} from "@/utils/settings-validation"

interface SettingsState extends Settings {
  apiKeys: Record<string, string>
  apiKeysLoaded: boolean
  apiKeyErrors: Record<string, string | null>
  setLanguage: (language: LanguagePreference) => void
  setTheme: (theme: ThemePreference) => void
  setConcurrency: (concurrency: number) => void
  setProject: (project: string | null) => void
  saveApiConfig: (config: ApiConfig, apiKey?: string) => Promise<void>
  deleteApiConfig: (configId: string) => Promise<string | null>
  setDefaultApiConfig: (configId: string) => void
  loadAllApiKeys: () => Promise<void>
  hydrateFromCore: (settings: Settings) => void
}

function extractSettings(state: Settings): Settings {
  return {
    language: state.language,
    theme: state.theme,
    concurrency: state.concurrency,
    project: state.project,
    apiConfigs: state.apiConfigs,
    defaultApiConfigId: state.defaultApiConfigId,
  }
}

let coreHydrated = false
const enqueueSettingsWrite = createCoreWriteQueue()

function syncSettingsToCore(state: Settings): void {
  if (!coreHydrated || !isTauriRuntime()) return
  const snapshot = extractSettings(state)
  enqueueSettingsWrite(() =>
    saveCoreSettings(snapshot).catch((error) => {
      console.error("Failed to sync settings to dw-core:", error)
    }),
  )
}

function nextDefault(configs: ApiConfig[]): string | null {
  return [...configs].sort((a, b) => a.createdAt - b.createdAt)[0]?.id ?? null
}

const defaultSettings = createDefaultSettings()

export const useSettingsStore = create<SettingsState>()(
  persist<SettingsState, [], [], Settings>(
    (set, get) => ({
      ...defaultSettings,
      apiKeys: {},
      apiKeysLoaded: false,
      apiKeyErrors: {},

      setLanguage: (language) => {
        set({ language })
        syncSettingsToCore(get())
      },
      setTheme: (theme) => {
        set({ theme })
        syncSettingsToCore(get())
      },
      setConcurrency: (concurrency) => {
        set({ concurrency: normalizeConcurrency(concurrency) })
        syncSettingsToCore(get())
      },
      setProject: (project) => {
        set({ project })
        syncSettingsToCore(get())
      },

      saveApiConfig: async (config, apiKey) => {
        const existing = get().apiConfigs.find((item) => item.id === config.id)
        if (apiKey?.trim()) {
          try {
            await saveApiKey(config.id, apiKey.trim())
            set((state) => ({
              apiKeys: { ...state.apiKeys, [config.id]: apiKey.trim() },
              apiKeyErrors: { ...state.apiKeyErrors, [config.id]: null },
            }))
          } catch (error) {
            set((state) => ({
              apiKeyErrors: {
                ...state.apiKeyErrors,
                [config.id]: error instanceof Error ? error.message : String(error),
              },
            }))
            throw error
          }
        } else if (!existing && !get().apiKeys[config.id]) {
          throw new Error("settings.errors.apiKeyRequired")
        }

        set((state) => {
          const apiConfigs = existing
            ? state.apiConfigs.map((item) => (item.id === config.id ? config : item))
            : [...state.apiConfigs, config]
          return {
            apiConfigs,
            defaultApiConfigId: state.defaultApiConfigId ?? config.id,
          }
        })
        syncSettingsToCore(get())
      },

      deleteApiConfig: async (configId) => {
        await deleteApiKey(configId)
        let replacement: string | null = null
        set((state) => {
          const apiConfigs = state.apiConfigs.filter((config) => config.id !== configId)
          replacement =
            state.defaultApiConfigId === configId
              ? nextDefault(apiConfigs)
              : state.defaultApiConfigId
          const { [configId]: _removedKey, ...apiKeys } = state.apiKeys
          const { [configId]: _removedError, ...apiKeyErrors } = state.apiKeyErrors
          return { apiConfigs, defaultApiConfigId: replacement, apiKeys, apiKeyErrors }
        })
        syncSettingsToCore(get())
        return replacement
      },

      setDefaultApiConfig: (configId) => {
        if (get().apiConfigs.some((config) => config.id === configId)) {
          set({ defaultApiConfigId: configId })
          syncSettingsToCore(get())
        }
      },

      hydrateFromCore: (settings) => {
        coreHydrated = true
        set({
          language: settings.language,
          theme: settings.theme,
          concurrency: normalizeConcurrency(settings.concurrency),
          project: settings.project,
          apiConfigs: settings.apiConfigs,
          defaultApiConfigId: settings.defaultApiConfigId,
        })
      },

      loadAllApiKeys: async () => {
        let configs = get().apiConfigs
        let migratedKey: string | null = null
        let migratedConfigCreated = false
        if (configs.length === 0 || configs.some((config) => config.id === LEGACY_API_CONFIG_ID)) {
          migratedKey = await migrateLegacyApiKey(LEGACY_API_CONFIG_ID)
          if (migratedKey && configs.length === 0) {
            const migrated = createApiConfig(LEGACY_API_CONFIG_ID, 0)
            configs = [migrated]
            set({ apiConfigs: configs, defaultApiConfigId: migrated.id })
            migratedConfigCreated = true
          }
        }
        if (migratedConfigCreated) {
          syncSettingsToCore(get())
        }

        const entries = await Promise.all(
          configs.map(async (config) => {
            if (config.id === LEGACY_API_CONFIG_ID && migratedKey) {
              return [config.id, migratedKey] as const
            }
            try {
              return [config.id, (await loadApiKey(config.id)) ?? ""] as const
            } catch (error) {
              set((state) => ({
                apiKeyErrors: {
                  ...state.apiKeyErrors,
                  [config.id]: error instanceof Error ? error.message : String(error),
                },
              }))
              return [config.id, ""] as const
            }
          }),
        )
        set({ apiKeys: Object.fromEntries(entries), apiKeysLoaded: true })
      },
    }),
    {
      name: "dw-settings",
      version: 6,
      migrate: migratePersistedSettings,
      partialize: (state) => ({
        language: state.language,
        theme: state.theme,
        concurrency: state.concurrency,
        project: state.project,
        apiConfigs: state.apiConfigs,
        defaultApiConfigId: state.defaultApiConfigId,
      }),
      onRehydrateStorage: () => (state) => {
        if (isTauriRuntime()) return
        void state?.loadAllApiKeys().catch((error) => {
          console.error("Failed to load API keys:", error)
          useSettingsStore.setState({ apiKeysLoaded: true })
        })
      },
    },
  ),
)
