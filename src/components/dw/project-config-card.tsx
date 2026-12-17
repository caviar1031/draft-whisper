import { Folder, FolderPlus, Trash, TriangleAlert, X } from "kubai-icons-react/line"
import { useCallback, useEffect, useState } from "react"
import { useTranslation } from "react-i18next"
import { ModalLayer } from "@/components/ui/modal-layer"
import { ScrollArea } from "@/components/ui/scroll-area"

interface ProjectConfigCardProps {
  currentProject: string | null
  projects: string[]
  onSelect: (project: string | null) => void
  onCreate: (name: string) => Promise<void>
  onDelete: (name: string) => Promise<void>
  onClose: () => void
  errorMessage?: string | null
}

export function ProjectConfigCard({
  currentProject,
  projects,
  onSelect,
  onCreate,
  onDelete,
  onClose,
  errorMessage,
}: ProjectConfigCardProps) {
  const { t } = useTranslation()
  const [newProjectName, setNewProjectName] = useState("")
  const [isCreating, setIsCreating] = useState(false)
  const [busyProject, setBusyProject] = useState<string | null>(null)

  useEffect(() => {
    // 聚焦到输入框
    if (isCreating) {
      const input = document.querySelector(".dw-project-input") as HTMLInputElement
      input?.focus()
    }
  }, [isCreating])

  const handleSelect = useCallback(
    (project: string) => {
      onSelect(project)
    },
    [onSelect],
  )

  const handleRemoveSelection = useCallback(() => {
    onSelect(null)
  }, [onSelect])

  const handleCreate = useCallback(async () => {
    const trimmed = newProjectName.trim()
    if (trimmed && !projects.includes(trimmed)) {
      setBusyProject(trimmed)
      try {
        await onCreate(trimmed)
        setNewProjectName("")
        setIsCreating(false)
      } catch {
        // 父组件通过 errorMessage 展示可读错误。
      } finally {
        setBusyProject(null)
      }
    }
  }, [newProjectName, projects, onCreate])

  const handleDelete = useCallback(
    async (project: string) => {
      if (!window.confirm(`Delete “${project}” and all of its cached audio?`)) return
      setBusyProject(project)
      try {
        await onDelete(project)
      } catch {
        // 父组件通过 errorMessage 展示可读错误。
      } finally {
        setBusyProject(null)
      }
    },
    [onDelete],
  )

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === "Enter") {
        e.preventDefault()
        void handleCreate()
      }
      if (e.key === "Escape" && isCreating) {
        e.preventDefault()
        e.stopPropagation()
        setIsCreating(false)
        setNewProjectName("")
      }
    },
    [handleCreate, isCreating],
  )

  return (
    <ModalLayer onClose={onClose} closeOnBackdrop>
      <ModalLayer.Panel
        className="dw-project-config-card"
        aria-labelledby="project-config-title"
        onKeyDown={handleKeyDown}
      >
        <div className="dw-project-config-header">
          <span id="project-config-title" className="dw-settings-title">
            {t("project.title")}
          </span>
          <button
            type="button"
            className="dw-settings-close"
            onClick={onClose}
            aria-label={t("common.close")}
          >
            <X size={16} strokeWidth={2} trigger="auto" />
          </button>
        </div>

        <ScrollArea className="dw-project-config-content">
          {errorMessage && (
            <div className="dw-error-detail" role="alert">
              <TriangleAlert className="dw-error-icon" size={14} strokeWidth={2} trigger="auto" />
              <span className="dw-error-msg">{errorMessage}</span>
            </div>
          )}
          <div className="dw-project-config-section">
            <div className="dw-project-config-label">{t("project.selected")}</div>
            {currentProject ? (
              <div className="dw-project-current">
                <Folder size={16} strokeWidth={2} trigger="auto" />
                <span>{currentProject}</span>
                <button
                  type="button"
                  className="dw-project-remove-btn"
                  onClick={handleRemoveSelection}
                  title={t("project.removeSelection")}
                  aria-label={t("project.removeSelection")}
                >
                  <X size={14} strokeWidth={2} trigger="auto" />
                </button>
              </div>
            ) : (
              <div className="dw-project-none">{t("project.none")}</div>
            )}
          </div>

          <div className="dw-project-config-section">
            <div className="dw-project-config-label">{t("project.available")}</div>
            {projects.length > 0 ? (
              <ScrollArea variant="menu" className="dw-project-list">
                {projects.map((project) => (
                  <div key={project} className="dw-project-item-row">
                    <button
                      type="button"
                      className={`dw-project-item ${project === currentProject ? "is-active" : ""}`}
                      onClick={() => handleSelect(project)}
                      disabled={busyProject !== null}
                    >
                      <Folder size={14} strokeWidth={2} trigger="auto" />
                      <span>{project}</span>
                    </button>
                    <button
                      type="button"
                      className="dw-project-remove-btn"
                      onClick={() => void handleDelete(project)}
                      disabled={busyProject !== null}
                      aria-label={`Delete ${project}`}
                      title={t("project.deleteProject")}
                    >
                      <Trash size={13} strokeWidth={2} trigger="auto" />
                    </button>
                  </div>
                ))}
              </ScrollArea>
            ) : (
              <div className="dw-project-empty">{t("project.empty")}</div>
            )}
          </div>

          <div className="dw-project-config-section">
            <div className="dw-project-config-label">{t("project.create")}</div>
            {isCreating ? (
              <div className="dw-project-create-row">
                <input
                  type="text"
                  className="dw-project-input"
                  placeholder={t("project.namePlaceholder")}
                  value={newProjectName}
                  onChange={(e) => setNewProjectName(e.target.value)}
                  maxLength={50}
                />
                <button
                  type="button"
                  className="dw-primary-btn"
                  disabled={
                    busyProject !== null ||
                    !newProjectName.trim() ||
                    projects.includes(newProjectName.trim())
                  }
                  onClick={() => void handleCreate()}
                >
                  {t("common.create")}
                </button>
                <button
                  type="button"
                  className="dw-pill-btn"
                  onClick={() => {
                    setIsCreating(false)
                    setNewProjectName("")
                  }}
                >
                  {t("common.cancel")}
                </button>
              </div>
            ) : (
              <button
                type="button"
                className="dw-project-create-btn"
                onClick={() => setIsCreating(true)}
              >
                <FolderPlus size={16} strokeWidth={2} trigger="auto" />
                <span>{t("project.create")}</span>
              </button>
            )}
          </div>
        </ScrollArea>
      </ModalLayer.Panel>
    </ModalLayer>
  )
}
