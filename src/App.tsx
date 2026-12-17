import { RotateCw, TriangleAlert, X } from "kubai-icons-react/line"
import { lazy, Suspense, useCallback, useEffect, useState } from "react"
import { useTranslation } from "react-i18next"
import { EmptyState } from "@/components/dw/empty-state"
import { type CardView, SentenceCard } from "@/components/dw/sentence-card"
import { TitleBar } from "@/components/dw/title-bar"
import { Toolbar, type ToolbarAction } from "@/components/dw/toolbar"
import { StatusBar, WindowShell } from "@/components/dw/window-shell"
import { ScrollArea } from "@/components/ui/scroll-area"
import { useAppKeyboardShortcuts } from "@/hooks/use-app-keyboard-shortcuts"
import { useAudioPlayback } from "@/hooks/use-audio-playback"
import { useCoreSync } from "@/hooks/use-core-sync"
import { useProjectActions } from "@/hooks/use-project-actions"
import { useTtsGeneration } from "@/hooks/use-tts-generation"
import { useWindowLifecycle } from "@/hooks/use-window-lifecycle"
import { useProjectStore } from "@/stores/project-store"
import { useSettingsStore } from "@/stores/settings-store"
import { useVoiceDesignStore } from "@/stores/voice-design-store"
import { useVoiceSampleStore } from "@/stores/voice-sample-store"
import type { SentenceStatus } from "@/types/sentence"
import { isDirectorModeAvailable, resolveSentenceEditTarget } from "@/utils/director-mode"
import { resolveEffectiveProjectVoice } from "@/utils/resolved-project-voice"
import { getTtsConfigurationError } from "@/utils/tts-config"

const SettingsPage = lazy(() =>
  import("@/components/dw/settings-page").then((module) => ({ default: module.SettingsPage })),
)
const ScriptEditor = lazy(() =>
  import("@/components/dw/script-editor").then((module) => ({ default: module.ScriptEditor })),
)
const ProjectConfigCard = lazy(() =>
  import("@/components/dw/project-config-card").then((module) => ({
    default: module.ProjectConfigCard,
  })),
)

type Phase = "empty" | "imported" | "generating" | "complete"

function App() {
  const { t } = useTranslation()
  const sentences = useProjectStore((s) => s.sentences)
  const updateSentence = useProjectStore((s) => s.updateSentence)
  const switchAudioVersion = useProjectStore((s) => s.switchAudioVersion)
  const loadProject = useProjectStore((s) => s.loadProject)
  const projectMode = useProjectStore((s) => s.mode)
  const projectOutputFormat = useProjectStore((s) => s.outputFormat)
  const projectApiConfigId = useProjectStore((s) => s.apiConfigId)
  const voiceConfigs = useProjectStore((s) => s.voiceConfigs)
  const setProjectMode = useProjectStore((s) => s.setMode)
  const setProjectOutputFormat = useProjectStore((s) => s.setOutputFormat)
  const setProjectApiConfigId = useProjectStore((s) => s.setApiConfigId)
  const setProjectVoice = useProjectStore((s) => s.setVoice)
  const setProjectVoiceDesignId = useProjectStore((s) => s.setVoiceDesignId)
  const setProjectVoiceDesignPrompt = useProjectStore((s) => s.setVoiceDesignPrompt)
  const setProjectVoiceCloneSampleId = useProjectStore((s) => s.setVoiceCloneSampleId)
  const setProjectVoiceClonePath = useProjectStore((s) => s.setVoiceClonePath)
  const setProjectPerformancePrompt = useProjectStore((s) => s.setPerformancePrompt)

  const project = useSettingsStore((s) => s.project)
  const apiConfigs = useSettingsStore((s) => s.apiConfigs)
  const apiKeys = useSettingsStore((s) => s.apiKeys)
  const language = useSettingsStore((s) => s.language)
  const theme = useSettingsStore((s) => s.theme)
  const defaultApiConfigId = useSettingsStore((s) => s.defaultApiConfigId)
  const voiceDesigns = useVoiceDesignStore((s) => s.designs)
  const voiceSamples = useVoiceSampleStore((s) => s.samples)

  const effectiveVoice = resolveEffectiveProjectVoice(
    { mode: projectMode, voiceConfigs },
    voiceDesigns,
    voiceSamples,
  )
  const selectedApiConfig = apiConfigs.find((config) => config.id === projectApiConfigId)
  const directorModeAvailable = isDirectorModeAvailable(
    selectedApiConfig?.provider,
    projectMode,
    effectiveVoice.voice,
  )

  const { playingId, playbackError, handlePlay, handlePause, clearPlaybackError } =
    useAudioPlayback()
  const { runGeneration, generateAll, retryFailed, cancelGeneration } = useTtsGeneration()

  const [editingId, setEditingId] = useState<string | null>(null)
  const [scriptEditorOpen, setScriptEditorOpen] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [projectConfigOpen, setProjectConfigOpen] = useState(false)
  const [directorMode, setDirectorMode] = useState(false)

  const effectiveDirectorMode = directorMode && directorModeAvailable

  useEffect(() => {
    if (!projectApiConfigId && defaultApiConfigId) setProjectApiConfigId(defaultApiConfigId)
  }, [defaultApiConfigId, projectApiConfigId, setProjectApiConfigId])

  useEffect(() => {
    if (!directorModeAvailable) setDirectorMode(false)
  }, [directorModeAvailable])

  useEffect(() => {
    const savedProject = useSettingsStore.getState().project
    loadProject(savedProject)
  }, [loadProject])

  const { alwaysOnTop, handleToggleAlwaysOnTop } = useWindowLifecycle({
    language,
    theme,
    project,
    sentences,
  })

  const handleScriptSaved = useCallback(() => {
    setScriptEditorOpen(false)
    setEditingId(null)
  }, [])

  const {
    projects,
    projectError,
    fetchProjects,
    handleSelectProject,
    handleCreateProject,
    handleDeleteProject,
    handleSaveScript,
  } = useProjectActions({
    cancelGeneration,
    handlePause,
    runGeneration,
    onScriptSaved: handleScriptSaved,
  })

  useCoreSync(fetchProjects)

  const handleOpenProjectConfig = useCallback(() => {
    void fetchProjects()
    setProjectConfigOpen(true)
  }, [fetchProjects])

  const handleCloseProjectConfig = useCallback(() => {
    setProjectConfigOpen(false)
  }, [])

  const phase: Phase =
    sentences.length === 0
      ? "empty"
      : sentences.some((s) => s.status === "generating" || s.status === "queued")
        ? "generating"
        : sentences.every((s) => s.status === "completed" || s.status === "failed")
          ? "complete"
          : "imported"

  const failedCount = sentences.filter((s) => s.status === "failed").length
  const ttsConfigurationError = getTtsConfigurationError(
    {
      apiConfigId: projectApiConfigId,
      mode: projectMode,
      outputFormat: projectOutputFormat,
      voice: effectiveVoice.voice,
      voiceDesignPrompt: effectiveVoice.voiceDesignPrompt,
      voiceClonePath: effectiveVoice.voiceClonePath,
    },
    apiConfigs,
    apiKeys,
  )
  const localizedTtsConfigurationError = ttsConfigurationError ? t(ttsConfigurationError) : null

  const handleOpenScriptEditor = useCallback(() => {
    setScriptEditorOpen(true)
  }, [])

  const handleToggleSettings = useCallback(() => {
    setSettingsOpen((current) => !current)
  }, [])

  const handleGenerateAll = useCallback(() => {
    generateAll(sentences.map((s) => s.id))
  }, [sentences, generateAll])

  const handleRetryAll = useCallback(() => {
    retryFailed(sentences.filter((s) => s.status === "failed").map((s) => s.id))
  }, [sentences, retryFailed])

  const handleRegenerateCard = useCallback(
    (id: string) => {
      void runGeneration([id])
    },
    [runGeneration],
  )

  const handleSwitchVersion = useCallback(
    (id: string, historyIndex: number) => {
      handlePause()
      switchAudioVersion(id, historyIndex)
    },
    [handlePause, switchAudioVersion],
  )

  const handleEditCard = useCallback((id: string) => {
    setEditingId(id)
  }, [])

  const handleToggleDirectorMode = useCallback(() => {
    if (!directorModeAvailable || editingId !== null) return
    setDirectorMode((current) => !current)
  }, [directorModeAvailable, editingId])

  const handleCommitEdit = useCallback(
    (id: string, text: string, styleInstruction: string) => {
      updateSentence(id, {
        text,
        styleInstruction,
        status: "pending",
        errorMessage: undefined,
        duration: null,
      })
      setEditingId(null)
      void runGeneration([id])
    },
    [updateSentence, runGeneration],
  )

  const handleCancelEdit = useCallback(() => {
    setEditingId(null)
  }, [])

  useAppKeyboardShortcuts({
    settingsOpen,
    modalOpen: scriptEditorOpen || projectConfigOpen,
    playingId,
    onToggleSettings: handleToggleSettings,
    onOpenScriptEditor: handleOpenScriptEditor,
    onToggleAlwaysOnTop: handleToggleAlwaysOnTop,
    onPlay: handlePlay,
    onPause: handlePause,
    onEdit: handleEditCard,
  })

  const toolbarAction: ToolbarAction =
    phase === "complete"
      ? {
          kind: "regenerate-all",
          disabled: Boolean(localizedTtsConfigurationError),
          disabledReason: localizedTtsConfigurationError ?? undefined,
        }
      : {
          kind: "generate",
          disabled:
            phase === "empty" || phase === "generating" || Boolean(localizedTtsConfigurationError),
          disabledReason: localizedTtsConfigurationError ?? undefined,
        }

  const handleToolbarAction = useCallback(() => {
    if (toolbarAction.kind === "generate" || toolbarAction.kind === "regenerate-all") {
      handleGenerateAll()
    }
  }, [toolbarAction, handleGenerateAll])

  const cardView = useCallback(
    (sentenceId: string, status: SentenceStatus): CardView => {
      if (editingId === sentenceId) return "editing"
      if (status === "generating") return "generating"
      if (status === "queued") return "queued"
      if (status === "failed") return "failed"
      if (status === "completed") return playingId === sentenceId ? "playing" : "ready"
      return "queued"
    },
    [editingId, playingId],
  )

  const statusBar = (() => {
    const count = sentences.length
    if (phase === "empty" || phase === "imported") {
      return { statusText: t("app.ready"), statusTone: "default" as const }
    }
    if (phase === "generating") {
      const done = sentences.filter((s) => s.status === "completed" || s.status === "failed").length
      const active = sentences.filter((s) => s.status === "generating").length
      return {
        statusText: t("app.generating", { done, total: count, active }),
        statusTone: "generating" as const,
      }
    }
    if (editingId !== null) {
      return { statusText: t("app.pendingEdit"), statusTone: "pending" as const }
    }
    if (failedCount > 0) {
      return {
        statusText: t("app.failedStatus", { count: failedCount, completed: count - failedCount }),
        statusTone: "error" as const,
      }
    }
    return { statusText: t("app.allReady"), statusTone: "ready" as const }
  })()

  return (
    <WindowShell>
      <TitleBar
        settingsOpen={settingsOpen}
        alwaysOnTop={alwaysOnTop}
        onToggleSettings={handleToggleSettings}
        onToggleAlwaysOnTop={handleToggleAlwaysOnTop}
      />

      {settingsOpen ? (
        <Suspense fallback={<div className="dw-page-loading">{t("app.loadingSettings")}</div>}>
          <SettingsPage />
        </Suspense>
      ) : (
        <>
          <Toolbar
            action={toolbarAction}
            hasContent={sentences.length > 0}
            onOpenScriptEditor={handleOpenScriptEditor}
            directorModeEnabled={effectiveDirectorMode}
            directorModeDisabled={!directorModeAvailable || editingId !== null}
            directorModeDisabledReason={
              editingId !== null ? t("app.directorModeEditing") : t("app.directorModeUnavailable")
            }
            onToggleDirectorMode={handleToggleDirectorMode}
            onAction={handleToolbarAction}
          />

          {playbackError && (
            <div className="dw-retry-all-bar" role="alert">
              <span className="dw-retry-all-label">
                <TriangleAlert
                  size={14}
                  strokeWidth={2}
                  trigger="auto"
                  style={{ color: "var(--state-error)" }}
                />
                <span className="dw-retry-all-message">
                  {t("app.playbackFailed", { error: playbackError })}
                </span>
              </span>
              <button
                type="button"
                className="dw-retry-all-close"
                onClick={clearPlaybackError}
                aria-label={t("common.close")}
                title={t("common.close")}
              >
                <X size={14} strokeWidth={2} trigger="auto" />
              </button>
            </div>
          )}

          {localizedTtsConfigurationError && sentences.length > 0 && (
            <div className="dw-retry-all-bar" role="alert">
              <span className="dw-retry-all-label">
                <TriangleAlert
                  size={14}
                  strokeWidth={2}
                  trigger="auto"
                  style={{ color: "var(--state-error)" }}
                />
                <span className="dw-retry-all-message">{localizedTtsConfigurationError}</span>
              </span>
              <button type="button" className="dw-retry-all-btn" onClick={handleOpenScriptEditor}>
                {t("app.configureVoice")}
              </button>
            </div>
          )}

          {failedCount > 0 && (
            <div className="dw-retry-all-bar">
              <span className="dw-retry-all-label">
                <TriangleAlert
                  size={14}
                  strokeWidth={2}
                  trigger="auto"
                  style={{ color: "var(--state-error)" }}
                />
                <span className="dw-retry-all-message">
                  {t("app.failedCount", { count: failedCount })}
                </span>
              </span>
              <button type="button" className="dw-retry-all-btn" onClick={handleRetryAll}>
                <RotateCw size={14} strokeWidth={2} trigger="auto" />
                {t("app.retryAll")}
              </button>
            </div>
          )}

          {phase === "empty" ? (
            <EmptyState />
          ) : (
            <ScrollArea className="sentence-list">
              {sentences.map((sentence, index) => (
                <SentenceCard
                  key={sentence.id}
                  sentence={sentence}
                  index={index}
                  view={cardView(sentence.id, sentence.status)}
                  queuedLabel={phase === "imported" ? t("app.idle") : t("app.queued")}
                  errorMessage={
                    sentence.status === "failed"
                      ? (sentence.errorMessage ?? t("app.generationFailed"))
                      : undefined
                  }
                  onPlay={() => void handlePlay(sentence.id)}
                  onPause={handlePause}
                  onRegenerate={() => handleRegenerateCard(sentence.id)}
                  onRetry={() => handleRegenerateCard(sentence.id)}
                  onEdit={() => handleEditCard(sentence.id)}
                  onCommitEdit={(text, styleInstruction) =>
                    handleCommitEdit(sentence.id, text, styleInstruction)
                  }
                  onCancelEdit={handleCancelEdit}
                  onSwitchVersion={(historyIndex) => handleSwitchVersion(sentence.id, historyIndex)}
                  directorInstructionAvailable={directorModeAvailable}
                  initialEditTarget={resolveSentenceEditTarget(
                    effectiveDirectorMode,
                    directorModeAvailable,
                  )}
                  generationDisabled={Boolean(localizedTtsConfigurationError)}
                  generationDisabledReason={localizedTtsConfigurationError ?? undefined}
                />
              ))}
            </ScrollArea>
          )}

          <StatusBar
            count={sentences.length}
            {...statusBar}
            project={project}
            onProjectClick={handleOpenProjectConfig}
          />
        </>
      )}

      {scriptEditorOpen && (
        <Suspense fallback={null}>
          <ScriptEditor
            mode={sentences.length > 0 ? "edit" : "import"}
            initialText={sentences.length > 0 ? sentences.map((s) => s.text).join("\n") : ""}
            ttsMode={projectMode}
            outputFormat={projectOutputFormat}
            apiConfigId={projectApiConfigId}
            apiConfigs={apiConfigs}
            voice={effectiveVoice.voice}
            voiceDesignId={voiceConfigs["voice-design"].presetId}
            voiceDesigns={voiceDesigns}
            voiceDesignPrompt={effectiveVoice.voiceDesignPrompt}
            voiceCloneSampleId={voiceConfigs["voice-clone"].sampleId}
            voiceSamples={voiceSamples}
            voiceClonePath={effectiveVoice.voiceClonePath}
            performancePrompt={effectiveVoice.performancePrompt}
            onSave={handleSaveScript}
            onClose={() => setScriptEditorOpen(false)}
            onModeChange={setProjectMode}
            onOutputFormatChange={setProjectOutputFormat}
            onApiConfigChange={setProjectApiConfigId}
            onVoiceChange={setProjectVoice}
            onVoiceDesignIdChange={(id) => {
              setProjectVoiceDesignId(id)
              setProjectVoiceDesignPrompt(voiceDesigns.find((item) => item.id === id)?.prompt ?? "")
            }}
            onVoiceDesignPromptChange={setProjectVoiceDesignPrompt}
            onVoiceCloneSampleIdChange={(id) => {
              setProjectVoiceCloneSampleId(id)
              setProjectVoiceClonePath(
                voiceSamples.find((item) => item.id === id)?.filePath ?? null,
              )
            }}
            onPerformancePromptChange={setProjectPerformancePrompt}
          />
        </Suspense>
      )}

      {projectConfigOpen && (
        <Suspense fallback={null}>
          <ProjectConfigCard
            currentProject={project}
            projects={projects}
            onSelect={handleSelectProject}
            onCreate={handleCreateProject}
            onDelete={handleDeleteProject}
            onClose={handleCloseProjectConfig}
            errorMessage={projectError}
          />
        </Suspense>
      )}
    </WindowShell>
  )
}

export default App
