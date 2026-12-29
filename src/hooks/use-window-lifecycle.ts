import { getCurrentWindow } from "@tauri-apps/api/window"
import { useCallback, useEffect, useRef, useState } from "react"
import i18n from "@/i18n"
import { readAudioAsUrl } from "@/services/audio"
import { disposeNativeMenu } from "@/services/native-menu"
import { flushCurrentProject } from "@/stores/project-store"
import type { Sentence } from "@/types/sentence"
import type { LanguagePreference, ThemePreference } from "@/types/settings"
import { isMacOSPlatform } from "@/utils/keyboard-shortcuts"
import { resolveLanguage } from "@/utils/settings-validation"
import { registerTauriListener } from "@/utils/tauri-listener"
import { applyTheme, getThemeMediaQuery } from "@/utils/theme"

interface UseWindowLifecycleOptions {
  language: LanguagePreference
  theme: ThemePreference
  project: string | null
  sentences: Sentence[]
}

export function useWindowLifecycle({
  language,
  theme,
  project,
  sentences,
}: UseWindowLifecycleOptions) {
  const [alwaysOnTop, setAlwaysOnTop] = useState(false)
  const closingRef = useRef(false)

  useEffect(() => {
    void i18n.changeLanguage(resolveLanguage(language))
  }, [language])

  useEffect(() => {
    applyTheme(theme)
    if (theme !== "system") return

    const mediaQuery = getThemeMediaQuery()
    if (!mediaQuery) return

    const handleSystemThemeChange = () => applyTheme("system")
    if (typeof mediaQuery.addEventListener === "function") {
      mediaQuery.addEventListener("change", handleSystemThemeChange)
      return () => mediaQuery.removeEventListener("change", handleSystemThemeChange)
    }

    mediaQuery.addListener(handleSystemThemeChange)
    return () => mediaQuery.removeListener(handleSystemThemeChange)
  }, [theme])

  // Flush pending project changes before hiding (macOS) or closing (Windows) the window.
  useEffect(() => {
    const win = getCurrentWindow()
    return registerTauriListener(() =>
      win.onCloseRequested(async (event) => {
        if (isMacOSPlatform) {
          event.preventDefault()
          if (closingRef.current) return
          closingRef.current = true
          try {
            await Promise.all([flushCurrentProject(), disposeNativeMenu()])
          } finally {
            try {
              await win.hide()
            } finally {
              closingRef.current = false
            }
          }
          return
        }

        if (closingRef.current) return
        event.preventDefault()
        closingRef.current = true
        try {
          await Promise.all([flushCurrentProject(), disposeNativeMenu()])
        } finally {
          try {
            await win.destroy()
          } catch {
            await win.close().catch(() => {})
          } finally {
            closingRef.current = false
          }
        }
      }),
    )
  }, [])

  // Preload audio Blob URLs so clicking Play remains synchronous inside the user gesture.
  const preloadedPathsRef = useRef(new Set<string>())
  const preloadedProjectRef = useRef<string | null>(project)
  useEffect(() => {
    if (preloadedProjectRef.current !== project) {
      preloadedPathsRef.current.clear()
      preloadedProjectRef.current = project
    }
    for (const s of sentences) {
      if (s.audioPath && !preloadedPathsRef.current.has(s.audioPath)) {
        preloadedPathsRef.current.add(s.audioPath)
        readAudioAsUrl(s.audioPath).catch(() => {})
      }
    }
  }, [project, sentences])

  const handleToggleAlwaysOnTop = useCallback(async () => {
    const newValue = !alwaysOnTop
    setAlwaysOnTop(newValue)
    try {
      const win = getCurrentWindow()
      await win.setAlwaysOnTop(newValue)
    } catch {
      // Ignore in web dev mode.
    }
  }, [alwaysOnTop])

  return { alwaysOnTop, handleToggleAlwaysOnTop }
}
