import type { Project } from "@/types/project"
import type { VoiceCloneSample, VoiceDesignPreset } from "@/types/voice-resource"
import { resolveProjectVoiceResources } from "@/utils/voice-resources"

export interface EffectiveProjectVoice {
  voice: string
  voiceDesignPrompt: string
  voiceClonePath: string | null
  performancePrompt: string
}

/**
 * Resolve the effective voice fields for a project across its active mode and
 * reusable voice-design / voice-clone resource libraries.
 */
export function resolveEffectiveProjectVoice(
  project: Pick<Project, "mode" | "voiceConfigs">,
  voiceDesigns: VoiceDesignPreset[],
  voiceSamples: VoiceCloneSample[],
): EffectiveProjectVoice {
  const resources = resolveProjectVoiceResources(
    {
      voiceDesignId: project.voiceConfigs["voice-design"].presetId,
      voiceDesignPrompt: project.voiceConfigs["voice-design"].prompt,
      voiceCloneSampleId: project.voiceConfigs["voice-clone"].sampleId,
      voiceClonePath: project.voiceConfigs["voice-clone"].samplePath,
    },
    voiceDesigns,
    voiceSamples,
  )

  const performancePrompt =
    project.mode === "basic"
      ? project.voiceConfigs.basic.performancePrompt
      : project.mode === "voice-clone"
        ? project.voiceConfigs["voice-clone"].performancePrompt
        : ""

  return {
    voice: project.voiceConfigs.basic.voice,
    voiceDesignPrompt: resources.voiceDesignPrompt,
    voiceClonePath: resources.voiceClonePath,
    performancePrompt,
  }
}
