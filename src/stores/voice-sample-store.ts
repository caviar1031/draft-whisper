import { create } from "zustand"
import { persist } from "zustand/middleware"
import { isTauriRuntime, saveCoreVoiceSamples } from "@/services/core"
import type { VoiceCloneSample } from "@/types/voice-resource"

interface VoiceSampleState {
  samples: VoiceCloneSample[]
  addSample: (sample: VoiceCloneSample) => void
  removeSample: (id: string) => void
  renameSample: (id: string, name: string) => void
  hydrateFromCore: (samples: VoiceCloneSample[]) => void
}

function syncSamplesToCore(samples: VoiceCloneSample[]): void {
  if (!isTauriRuntime()) return
  void saveCoreVoiceSamples(samples).catch((error) => {
    console.error("Failed to sync voice samples to dw-core:", error)
  })
}

export const useVoiceSampleStore = create<VoiceSampleState>()(
  persist(
    (set, get) => ({
      samples: [],

      addSample: (sample) => {
        set((state) => ({ samples: [...state.samples, sample] }))
        syncSamplesToCore(get().samples)
      },

      removeSample: (id) => {
        set((state) => ({
          samples: state.samples.filter((s) => s.id !== id),
        }))
        syncSamplesToCore(get().samples)
      },

      renameSample: (id, name) => {
        set((state) => ({
          samples: state.samples.map((s) => (s.id === id ? { ...s, name } : s)),
        }))
        syncSamplesToCore(get().samples)
      },

      hydrateFromCore: (samples) => {
        set({ samples })
      },
    }),
    {
      name: "dw-voice-samples",
      version: 2,
      migrate: (persisted) => {
        const state = persisted as { samples?: Array<Record<string, unknown>> }
        return {
          samples: (state.samples ?? [])
            .filter((sample) => sample.format === "wav" || sample.format === "mp3")
            .map((sample) => ({
              ...sample,
              durationMs: typeof sample.durationMs === "number" ? sample.durationMs : null,
            })),
        }
      },
    },
  ),
)
