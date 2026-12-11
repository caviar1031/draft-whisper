import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"
import type { Project } from "@/types/project"
import type { SentenceStatus } from "@/types/sentence"
import type { Settings } from "@/types/settings"
import type { VoiceCloneSample, VoiceDesignPreset } from "@/types/voice-resource"

export interface McpConnectionInfo {
  httpUrl: string | null
  binaryPath: string
  binaryExists: boolean
  dataDir: string
  skillPath: string
  syncActive: boolean
  setupPromptZh: string
  setupPromptEn: string
}

export interface LegacyFrontendSnapshot {
  settings: Settings | null
  voiceDesigns: VoiceDesignPreset[]
  voiceSamples: VoiceCloneSample[]
  defaultProject: Project | null
  namedProjects: Record<string, Project>
}

export type CoreEvent =
  | { type: "project-updated"; project: string | null; revision: number }
  | { type: "projects-list-updated" }
  | { type: "settings-updated" }
  | { type: "voice-resources-updated" }
  | {
      type: "generation-progress"
      project: string | null
      sentence_id: string
      status: SentenceStatus
      audio_path: string | null
      error_message: string | null
    }

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
}

export async function getCoreSettings(): Promise<Settings> {
  return invoke<Settings>("dw_get_settings")
}

export async function saveCoreSettings(settings: Settings): Promise<Settings> {
  return invoke<Settings>("dw_save_settings", { settings })
}

export async function getCoreProject(project: string | null): Promise<Project> {
  return invoke<Project>("dw_get_project", { project })
}

export async function saveCoreProject(
  projectName: string | null,
  project: Project,
): Promise<Project> {
  return invoke<Project>("dw_save_project", { projectName, project })
}

export async function listCoreVoiceDesigns(): Promise<VoiceDesignPreset[]> {
  return invoke<VoiceDesignPreset[]>("dw_list_voice_designs")
}

export async function saveCoreVoiceDesigns(
  designs: VoiceDesignPreset[],
): Promise<VoiceDesignPreset[]> {
  return invoke<VoiceDesignPreset[]>("dw_save_voice_designs", { designs })
}

export async function listCoreVoiceSamples(): Promise<VoiceCloneSample[]> {
  return invoke<VoiceCloneSample[]>("dw_list_voice_samples")
}

export async function saveCoreVoiceSamples(
  samples: VoiceCloneSample[],
): Promise<VoiceCloneSample[]> {
  return invoke<VoiceCloneSample[]>("dw_save_voice_samples", { samples })
}

export async function migrateLegacyStorage(snapshot: LegacyFrontendSnapshot): Promise<boolean> {
  return invoke<boolean>("dw_migrate_legacy_storage", { snapshot })
}

export async function getMcpInfo(): Promise<McpConnectionInfo> {
  return invoke<McpConnectionInfo>("dw_get_mcp_info")
}

export async function subscribeCoreEvents(
  handler: (event: CoreEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {}
  }
  return listen<CoreEvent>("dw:core-event", (event) => {
    handler(event.payload)
  })
}
