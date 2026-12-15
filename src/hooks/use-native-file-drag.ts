import { useCallback, useEffect, useRef } from "react"
import { nativeDragFile } from "@/services/audio"

const WINDOWS_DRAG_THRESHOLD_PX = 4
const isWindows = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows")

interface UseNativeFileDragOptions {
  audioPath: string | null
  enabled: boolean
  onError: (message: string) => void
  onClearError: () => void
}

/**
 * Encapsulates cross-platform native file drag initiation (immediate AppKit
 * gesture on macOS; small pointer-movement threshold before modal OLE drag on Windows).
 */
export function useNativeFileDrag({
  audioPath,
  enabled,
  onError,
  onClearError,
}: UseNativeFileDragOptions) {
  const dragGestureCleanupRef = useRef<(() => void) | null>(null)

  const startNativeDrag = useCallback(
    (path: string) => {
      onClearError()
      setTimeout(() => {
        void nativeDragFile(path).catch((error) => {
          onError(error instanceof Error ? error.message : String(error))
        })
      }, 0)
    },
    [onClearError, onError],
  )

  useEffect(() => {
    return () => {
      dragGestureCleanupRef.current?.()
    }
  }, [])

  const handleDragPointerDown = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      if (!audioPath || !enabled || event.button !== 0) return

      dragGestureCleanupRef.current?.()
      event.preventDefault()
      event.stopPropagation()

      const path = audioPath
      if (!isWindows) {
        startNativeDrag(path)
        return
      }

      const startX = event.clientX
      const startY = event.clientY
      const pointerId = event.pointerId

      const cleanup = () => {
        window.removeEventListener("pointermove", handlePointerMove, true)
        window.removeEventListener("pointerup", handlePointerEnd, true)
        window.removeEventListener("pointercancel", handlePointerEnd, true)
        if (dragGestureCleanupRef.current === cleanup) {
          dragGestureCleanupRef.current = null
        }
      }

      const handlePointerMove = (moveEvent: PointerEvent) => {
        if (moveEvent.pointerId !== pointerId) return
        if ((moveEvent.buttons & 1) === 0) {
          cleanup()
          return
        }
        const distance = Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY)
        if (distance < WINDOWS_DRAG_THRESHOLD_PX) return
        moveEvent.preventDefault()
        cleanup()
        startNativeDrag(path)
      }

      const handlePointerEnd = (endEvent: PointerEvent) => {
        if (endEvent.pointerId !== pointerId) return
        cleanup()
      }

      dragGestureCleanupRef.current = cleanup
      window.addEventListener("pointermove", handlePointerMove, true)
      window.addEventListener("pointerup", handlePointerEnd, true)
      window.addEventListener("pointercancel", handlePointerEnd, true)
    },
    [audioPath, enabled, startNativeDrag],
  )

  return { handleDragPointerDown }
}
