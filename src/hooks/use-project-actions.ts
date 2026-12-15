import { useCallback, useState } from "react"
import { getCoreProject, isTauriRuntime } from "@/services/core"
import { createProject, deleteProject, listProjects } from "@/services/projects"
import { deleteStoredProject, useProjectStore } from "@/stores/project-store"
import { useSettingsStore } from "@/stores/settings-store"
import type { SentenceStatus } from "@/types/sentence"
import { generateSentenceId } from "@/utils/id"
import { parseScriptLines } from "@/utils/script-lines"

interface UseProjectActionsOptions {
  cancelGeneration: () => void
  handlePause: () => void
  runGeneration: (ids: string[]) => Promise<void>
  onScriptSaved?: () => void
}

export function useProjectActions({
  cancelGeneration,
  handlePause,
  runGeneration,
  onScriptSaved,
}: UseProjectActionsOptions) {
  const sentences = useProjectStore((s) => s.sentences)
  const setSentences = useProjectStore((s) => s.setSentences)
  const loadProject = useProjectStore((s) => s.loadProject)
  const discardAndLoadProject = useProjectStore((s) => s.discardAndLoadProject)
  const hydrateFromCore = useProjectStore((s) => s.hydrateFromCore)

  const project = useSettingsStore((s) => s.project)
  const setProject = useSettingsStore((s) => s.setProject)

  const [projects, setProjects] = useState<string[]>([])
  const [projectError, setProjectError] = useState<string | null>(null)

  const fetchProjects = useCallback(async () => {
    try {
      const projectList = await listProjects()
      setProjects(projectList)
      setProjectError(null)
      return projectList
    } catch (error) {
      console.error("Failed to fetch projects:", error)
      setProjectError(error instanceof Error ? error.message : String(error))
      return undefined
    }
  }, [])

  const switchToProject = useCallback(
    (selectedProject: string | null) => {
      cancelGeneration()
      handlePause()
      loadProject(selectedProject)
      setProject(selectedProject)
      if (isTauriRuntime()) {
        void getCoreProject(selectedProject)
          .then((data) => hydrateFromCore(selectedProject, data))
          .catch((error) => console.error("Failed to hydrate switched project:", error))
      }
    },
    [cancelGeneration, handlePause, hydrateFromCore, loadProject, setProject],
  )

  const handleCreateProject = useCallback(
    async (name: string) => {
      try {
        const updatedProjects = await createProject(name)
        setProjects(updatedProjects)
        switchToProject(name)
        setProjectError(null)
      } catch (error) {
        console.error("Failed to create project:", error)
        setProjectError(error instanceof Error ? error.message : String(error))
        throw error
      }
    },
    [switchToProject],
  )

  const handleDeleteProject = useCallback(
    async (name: string) => {
      try {
        if (project === name) {
          cancelGeneration()
          handlePause()
          // Detach from the project being deleted without flushing pending writes
          // so a debounced save cannot write to a deleted project.
          discardAndLoadProject(null)
          setProject(null)
        }
        const updatedProjects = await deleteProject(name)
        setProjects(updatedProjects)
        deleteStoredProject(name)
        if (project === name && isTauriRuntime()) {
          void getCoreProject(null)
            .then((data) => hydrateFromCore(null, data))
            .catch((error) => console.error("Failed to hydrate default project:", error))
        }
        setProjectError(null)
      } catch (error) {
        console.error("Failed to delete project:", error)
        setProjectError(error instanceof Error ? error.message : String(error))
        throw error
      }
    },
    [cancelGeneration, discardAndLoadProject, handlePause, hydrateFromCore, project, setProject],
  )

  const handleSaveScript = useCallback(
    (text: string) => {
      onScriptSaved?.()
      cancelGeneration()
      handlePause()

      const lines = parseScriptLines(text)
      if (sentences.length === 0) {
        const newSentences = lines.map((line, i) => ({
          id: generateSentenceId(i, line),
          text: line,
          styleInstruction: "",
          status: "pending" as SentenceStatus,
          audioPath: null,
          audioHistory: [],
          duration: null,
        }))
        setSentences(newSentences)
        void runGeneration(newSentences.map((s) => s.id))
      } else {
        const newSentences = lines.map((line, i) => {
          const old = sentences[i]
          if (old && old.text === line) return old
          if (old) {
            return {
              ...old,
              text: line,
              status: "pending" as SentenceStatus,
              errorMessage: undefined,
              duration: null,
            }
          }
          return {
            id: generateSentenceId(i, line),
            text: line,
            styleInstruction: "",
            status: "pending" as SentenceStatus,
            audioPath: null,
            audioHistory: [],
            duration: null,
          }
        })
        setSentences(newSentences)
        const pendingIds = newSentences.filter((s) => s.status === "pending").map((s) => s.id)
        if (pendingIds.length > 0) void runGeneration(pendingIds)
      }
    },
    [cancelGeneration, handlePause, onScriptSaved, runGeneration, sentences, setSentences],
  )

  return {
    projects,
    projectError,
    clearProjectError: () => setProjectError(null),
    fetchProjects,
    handleSelectProject: switchToProject,
    handleCreateProject,
    handleDeleteProject,
    handleSaveScript,
  }
}
