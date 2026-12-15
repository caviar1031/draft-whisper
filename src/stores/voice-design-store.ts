import { create } from "zustand"
import { persist } from "zustand/middleware"
import { isTauriRuntime, saveCoreVoiceDesigns } from "@/services/core"
import type { VoiceDesignPreset } from "@/types/voice-resource"
import { createCoreWriteQueue } from "@/utils/core-write-queue"

interface VoiceDesignState {
  designs: VoiceDesignPreset[]
  saveDesign: (design: VoiceDesignPreset) => void
  removeDesign: (id: string) => void
  hydrateFromCore: (designs: VoiceDesignPreset[]) => void
}

let coreHydrated = false
const enqueueDesignWrite = createCoreWriteQueue()

function syncDesignsToCore(designs: VoiceDesignPreset[]): void {
  if (!coreHydrated || !isTauriRuntime()) return
  const snapshot = designs
  enqueueDesignWrite(() =>
    saveCoreVoiceDesigns(snapshot).catch((error) => {
      console.error("Failed to sync voice designs to dw-core:", error)
    }),
  )
}

export const useVoiceDesignStore = create<VoiceDesignState>()(
  persist(
    (set, get) => ({
      designs: [],
      saveDesign: (design) => {
        set((state) => ({
          designs: state.designs.some((item) => item.id === design.id)
            ? state.designs.map((item) => (item.id === design.id ? design : item))
            : [...state.designs, design],
        }))
        syncDesignsToCore(get().designs)
      },
      removeDesign: (id) => {
        set((state) => ({ designs: state.designs.filter((design) => design.id !== id) }))
        syncDesignsToCore(get().designs)
      },
      hydrateFromCore: (designs) => {
        coreHydrated = true
        set({ designs })
      },
    }),
    { name: "dw-voice-designs", version: 1 },
  ),
)
