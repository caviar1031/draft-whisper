import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  CirclePause,
  GripVertical,
  Pencil,
  PlayCircle,
  Plus,
  RotateCw,
  TriangleAlert,
} from "kubai-icons-react/line"
import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import { useTranslation } from "react-i18next"
import { useNativeFileDrag } from "@/hooks/use-native-file-drag"
import { copyAudioToClipboard, showInFinder } from "@/services/audio"
import { popupNativeMenu } from "@/services/native-menu"
import type { Sentence } from "@/types/sentence"
import type { SentenceEditTarget } from "@/utils/director-mode"
import { keyboardShortcutLabels } from "@/utils/keyboard-shortcuts"

// 卡片可视状态 — 由 status 派生 + 播放/编辑等 UI 状态叠加
export type CardView = "queued" | "generating" | "ready" | "playing" | "failed" | "editing"

const isWindows = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows")

interface SentenceCardProps {
  sentence: Sentence
  index: number
  view: CardView
  errorMessage?: string
  queuedLabel?: string
  onPlay: () => void
  onPause: () => void
  onRegenerate: () => void
  onRetry: () => void
  onEdit: () => void
  onCommitEdit: (text: string, styleInstruction: string) => void
  onCancelEdit: () => void
  onSwitchVersion: (historyIndex: number) => void
  directorInstructionAvailable?: boolean
  initialEditTarget?: SentenceEditTarget
  generationDisabled?: boolean
  generationDisabledReason?: string
}

export function SentenceCard({
  sentence,
  index,
  view,
  errorMessage,
  queuedLabel = "Queued",
  onPlay,
  onPause,
  onRegenerate,
  onRetry,
  onEdit,
  onCommitEdit,
  onCancelEdit,
  onSwitchVersion,
  directorInstructionAvailable = false,
  initialEditTarget = "text",
  generationDisabled = false,
  generationDisabledReason,
}: SentenceCardProps) {
  const { t } = useTranslation()
  const [copied, setCopied] = useState(false)
  const copyTimer = useRef<number | undefined>(undefined)
  const [actionError, setActionError] = useState<string | null>(null)
  const cardRef = useRef<HTMLDivElement>(null)

  const historyCount = sentence.audioHistory.length
  const currentIndex = useMemo(() => {
    if (!sentence.audioPath || historyCount === 0) return -1
    return sentence.audioHistory.findIndex((v) => v.audioPath === sentence.audioPath)
  }, [sentence.audioPath, sentence.audioHistory, historyCount])

  const clearActionError = useCallback(() => setActionError(null), [])
  const { handleDragPointerDown } = useNativeFileDrag({
    audioPath: sentence.audioPath,
    enabled: view === "ready",
    onError: setActionError,
    onClearError: clearActionError,
  })

  useEffect(() => () => window.clearTimeout(copyTimer.current), [])

  function handleContextMenu(event: React.MouseEvent) {
    const path = sentence.audioPath
    if (view !== "ready" || !path) return
    event.preventDefault()
    event.stopPropagation()
    setCopied(false)

    function reportError(error: unknown) {
      if (!cardRef.current) return
      setActionError(error instanceof Error ? error.message : String(error))
    }

    void popupNativeMenu([
      {
        text: t("sentence.copyAudio"),
        action: () => {
          void copyAudioToClipboard(path).then(() => {
            if (!cardRef.current) return
            clearActionError()
            setCopied(true)
            window.clearTimeout(copyTimer.current)
            copyTimer.current = window.setTimeout(() => setCopied(false), 1500)
          }, reportError)
        },
      },
      {
        text: t(isWindows ? "sentence.showExplorer" : "sentence.showFinder"),
        action: () => {
          void showInFinder(path).then(() => {
            if (cardRef.current) clearActionError()
          }, reportError)
        },
      },
    ]).catch(reportError)
  }

  const cardClassName = [
    "dw-sentence-card",
    view === "playing" ? "is-playing" : "",
    view === "generating" ? "is-generating" : "",
    view === "failed" ? "is-failed" : "",
    view === "editing" ? "is-editing" : "",
  ]
    .filter(Boolean)
    .join(" ")

  // 编辑态
  if (view === "editing") {
    return (
      <EditingCard
        sentence={sentence}
        index={index}
        className={cardClassName}
        onCommit={onCommitEdit}
        onCancel={onCancelEdit}
        directorInstructionAvailable={directorInstructionAvailable}
        initialEditTarget={initialEditTarget}
      />
    )
  }

  const statusDotClass = `dw-status-dot is-${view}`
  const statusTextClass = `dw-status-text is-${view}`
  const statusLabel = viewLabel(view, queuedLabel, t)
  const audioPlayable = view === "ready" || view === "playing"
  const sentenceKeyboardShortcuts = [
    "ArrowUp",
    "ArrowDown",
    ...(audioPlayable ? ["Space"] : []),
    ...(view === "ready" ? ["E"] : []),
  ].join(" ")
  const sentenceKeyboardHint = [
    `${keyboardShortcutLabels.navigateSentences}: ${t("sentence.keyboardHint")}`,
    ...(audioPlayable
      ? [
          `${keyboardShortcutLabels.playPauseSentence}: ${t("sentence.play")} / ${t("sentence.pause")}`,
        ]
      : []),
    ...(view === "ready" ? [`${keyboardShortcutLabels.editSentence}: ${t("common.edit")}`] : []),
  ].join(" · ")

  return (
    // biome-ignore lint/a11y/useSemanticElements: Sentence cards group controls outside a form.
    <div
      ref={cardRef}
      className={cardClassName}
      data-sentence-id={sentence.id}
      data-sentence-playable={audioPlayable ? "true" : undefined}
      data-sentence-editable={view === "ready" ? "true" : undefined}
      role="group"
      aria-label={t("sentence.keyboardGroup", { index: index + 1 })}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: This group is a documented keyboard shortcut focus target.
      tabIndex={0}
      aria-keyshortcuts={sentenceKeyboardShortcuts}
      title={sentenceKeyboardHint}
      onContextMenu={handleContextMenu}
    >
      <div className="dw-drag-handle" onPointerDown={handleDragPointerDown}>
        <GripVertical size={16} strokeWidth={2} trigger="auto" />
      </div>

      <div className="dw-sentence-body">
        <div className={`dw-sentence-text${view === "queued" ? " dw-sentence-text--muted" : ""}`}>
          {sentence.text}
        </div>
        <div className="dw-sentence-meta">
          <span className={statusDotClass} />
          <span className={statusTextClass}>{statusLabel}</span>
          {view === "ready" && copied && (
            <span className={statusTextClass} role="status">
              {t("sentence.copied")}
            </span>
          )}
          {directorInstructionAvailable && (sentence.styleInstruction ?? "").trim().length > 0 && (
            <span
              className="dw-style-instruction-indicator"
              title={sentence.styleInstruction ?? ""}
            >
              {t("sentence.directorInstruction")}
            </span>
          )}
          {view === "ready" && historyCount > 1 && (
            <div className="dw-version-nav">
              <button
                type="button"
                className="dw-version-btn"
                disabled={currentIndex <= 0}
                onClick={() => onSwitchVersion(currentIndex - 1)}
                aria-label={t("sentence.previous")}
              >
                <ChevronLeft size={12} strokeWidth={2.5} trigger="auto" />
              </button>
              <span className="dw-version-label">
                {currentIndex + 1}/{historyCount}
              </span>
              <button
                type="button"
                className="dw-version-btn"
                disabled={currentIndex >= historyCount - 1}
                onClick={() => onSwitchVersion(currentIndex + 1)}
                aria-label={t("sentence.next")}
              >
                <ChevronRight size={12} strokeWidth={2.5} trigger="auto" />
              </button>
            </div>
          )}
          {view === "playing" && <Waveform bars={5} />}
          {view === "generating" && (
            <>
              <Waveform bars={3} />
              <span className="dw-spinner" />
            </>
          )}
          {view === "failed" && errorMessage && (
            <div className="dw-error-detail">
              <TriangleAlert className="dw-error-icon" size={12} strokeWidth={2} trigger="auto" />
              <span className="dw-error-msg" title={errorMessage}>
                {errorMessage}
              </span>
            </div>
          )}
          {view === "ready" && actionError && (
            <div className="dw-error-detail">
              <TriangleAlert className="dw-error-icon" size={12} strokeWidth={2} trigger="auto" />
              <span className="dw-error-msg" title={actionError}>
                {actionError}
              </span>
            </div>
          )}
        </div>
      </div>
      <div className="dw-card-actions">
        {renderActions(
          view,
          onPlay,
          onPause,
          onRegenerate,
          onRetry,
          onEdit,
          generationDisabled,
          t,
          generationDisabledReason,
        )}
      </div>
    </div>
  )
}

function renderActions(
  view: CardView,
  onPlay: () => void,
  onPause: () => void,
  onRegenerate: () => void,
  onRetry: () => void,
  onEdit: () => void,
  generationDisabled: boolean,
  t: (key: string) => string,
  generationDisabledReason?: string,
) {
  if (view === "ready") {
    return (
      <>
        <button
          type="button"
          className="dw-action-btn dw-regen-btn"
          aria-label={t("sentence.edit")}
          onClick={onEdit}
          title={t("common.edit")}
        >
          <Pencil size={14} strokeWidth={2} trigger="auto" />
        </button>
        <button
          type="button"
          className="dw-action-btn dw-play-btn"
          aria-label={t("sentence.play")}
          onClick={onPlay}
        >
          <PlayCircle size={20} strokeWidth={2} trigger="auto" />
        </button>
        <button
          type="button"
          className="dw-action-btn dw-regen-btn"
          aria-label={t("sentence.regenerate")}
          onClick={onRegenerate}
          disabled={generationDisabled}
          title={generationDisabledReason}
        >
          <RotateCw size={16} strokeWidth={2} trigger="auto" />
        </button>
      </>
    )
  }
  if (view === "playing") {
    return (
      <>
        <button
          type="button"
          className="dw-action-btn dw-pause-btn"
          aria-label={t("sentence.pause")}
          onClick={onPause}
        >
          <CirclePause size={20} strokeWidth={2} trigger="auto" />
        </button>
        <button
          type="button"
          className="dw-action-btn dw-regen-btn"
          aria-label={t("sentence.regenerate")}
          disabled
          aria-hidden="true"
          tabIndex={-1}
          style={{ opacity: 0 }}
        >
          <RotateCw size={16} strokeWidth={2} trigger="none" />
        </button>
      </>
    )
  }
  if (view === "failed") {
    return (
      <button
        type="button"
        className="dw-retry-btn"
        aria-label={t("sentence.retry")}
        onClick={onRetry}
        disabled={generationDisabled}
        title={generationDisabledReason}
      >
        <RotateCw size={11} strokeWidth={2} trigger="auto" />
        {t("sentence.retry")}
      </button>
    )
  }
  // queued / generating — 无可点击操作
  return null
}

// Editing card with sentence text and optional per-sentence director instruction.
interface EditingCardProps {
  sentence: Sentence
  index: number
  className: string
  onCommit: (text: string, styleInstruction: string) => void
  onCancel: () => void
  directorInstructionAvailable: boolean
  initialEditTarget: SentenceEditTarget
}

function EditingCard({
  sentence,
  className,
  onCommit,
  onCancel,
  directorInstructionAvailable,
  initialEditTarget,
}: EditingCardProps) {
  const { t } = useTranslation()
  const [value, setValue] = useState(sentence.text)
  const [styleInstruction, setStyleInstruction] = useState(sentence.styleInstruction ?? "")
  const [styleInstructionOpen, setStyleInstructionOpen] = useState(initialEditTarget === "style")
  const textareaRef = useRef<HTMLTextAreaElement>(null)
  const styleTextareaRef = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    if (initialEditTarget !== "text") return
    textareaRef.current?.focus()
    textareaRef.current?.select()
  }, [initialEditTarget])

  useEffect(() => {
    if (!styleInstructionOpen) return
    const animationFrame = window.requestAnimationFrame(() => {
      const textarea = styleTextareaRef.current
      if (!textarea) return
      textarea.focus()
      textarea.setSelectionRange(textarea.value.length, textarea.value.length)
    })
    return () => window.cancelAnimationFrame(animationFrame)
  }, [styleInstructionOpen])

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault()
      onCommit(value.trim() || sentence.text, styleInstruction.trim())
    } else if (e.key === "Escape") {
      e.preventDefault()
      onCancel()
    }
  }

  return (
    <div className={className}>
      <div className="dw-drag-handle">
        <GripVertical size={16} strokeWidth={2} trigger="auto" />
      </div>
      <div className="dw-sentence-body">
        <textarea
          ref={textareaRef}
          className="dw-editing-textarea"
          rows={3}
          value={value}
          aria-label={t("sentence.edit")}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={handleKeyDown}
          maxLength={500}
        />
        <div className="dw-editing-hint">
          <span className="dw-editing-hint-main">
            <span className="dw-status-text is-pending">{t("sentence.pending")}</span>
            <span>{t("sentence.editHint")}</span>
          </span>
          <span>{value.length} / 500</span>
        </div>
        {directorInstructionAvailable && (
          <div className="dw-style-instruction-editor">
            <button
              type="button"
              className="dw-style-instruction-toggle"
              aria-expanded={styleInstructionOpen}
              onClick={() => setStyleInstructionOpen((current) => !current)}
            >
              <span className="dw-style-instruction-toggle-main">
                {styleInstruction.length > 0 ? (
                  <Pencil size={12} strokeWidth={2} trigger="auto" />
                ) : (
                  <Plus size={13} strokeWidth={2} trigger="auto" />
                )}
                <span>{t("sentence.directorInstruction")}</span>
                {!styleInstructionOpen && styleInstruction.length > 0 && (
                  <span className="dw-style-instruction-summary">{styleInstruction}</span>
                )}
              </span>
              {styleInstructionOpen ? (
                <ChevronUp size={13} strokeWidth={2} trigger="auto" />
              ) : (
                <ChevronDown size={13} strokeWidth={2} trigger="auto" />
              )}
            </button>
            {styleInstructionOpen && (
              <div className="dw-style-instruction-content">
                <textarea
                  ref={styleTextareaRef}
                  id={`style-${sentence.id}`}
                  className="dw-style-instruction-textarea"
                  rows={2}
                  value={styleInstruction}
                  aria-label={t("sentence.directorInstruction")}
                  placeholder={t("sentence.directorInstructionPlaceholder")}
                  onChange={(event) => setStyleInstruction(event.target.value)}
                  onKeyDown={handleKeyDown}
                  maxLength={1024}
                />
                {styleInstruction.length >= 900 && (
                  <div className="dw-style-instruction-meta">
                    <span>{styleInstruction.length} / 1024</span>
                  </div>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  )
}

function viewLabel(view: CardView, queuedLabel: string, t: (key: string) => string): string {
  switch (view) {
    case "queued":
      return queuedLabel
    case "generating":
      return t("sentence.generating")
    case "ready":
      return t("sentence.ready")
    case "playing":
      return t("sentence.playing")
    case "failed":
      return t("sentence.failed")
    case "editing":
      return t("sentence.pending")
  }
}

// 波形动画 — 纯 CSS 实现，bars 控制竖条数量
export function Waveform({ bars = 5 }: { bars?: number }) {
  return (
    <div className="dw-waveform" aria-hidden="true">
      {Array.from({ length: bars }).map((_, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: decorative static bars never reorder
        <span key={i} className="dw-waveform-bar" />
      ))}
    </div>
  )
}
