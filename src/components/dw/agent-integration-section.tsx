import { Check, Copy, Download, Trash } from "kubai-icons-react/line"
import { useEffect, useRef, useState } from "react"
import { useTranslation } from "react-i18next"
import {
  type AgentIntegrationInfo,
  getAgentInfo,
  installCli,
  isTauriRuntime,
  uninstallCli,
} from "@/services/core"

type CopySlot = "path" | "prompt"
type BusyAction = "install" | "uninstall" | null

export function AgentIntegrationSection() {
  const { t, i18n } = useTranslation()
  const [info, setInfo] = useState<AgentIntegrationInfo | null>(null)
  const [copiedSlot, setCopiedSlot] = useState<CopySlot | null>(null)
  const [busyAction, setBusyAction] = useState<BusyAction>(null)
  const [installError, setInstallError] = useState<string | null>(null)
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => {
    if (!isTauriRuntime()) return
    void getAgentInfo()
      .then(setInfo)
      .catch((error) => console.error("Failed to load agent integration info:", error))
    return () => {
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current)
    }
  }, [])

  const copyText = async (slot: CopySlot, text: string) => {
    if (!text) return
    try {
      await navigator.clipboard.writeText(text)
      setCopiedSlot(slot)
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current)
      copyTimerRef.current = setTimeout(() => {
        copyTimerRef.current = null
        setCopiedSlot((cur) => (cur === slot ? null : cur))
      }, 1600)
    } catch (error) {
      console.error("Failed to copy agent setup text:", error)
    }
  }

  const handleInstallCli = async () => {
    if (busyAction !== null) return
    setBusyAction("install")
    setInstallError(null)
    try {
      const updated = await installCli()
      setInfo(updated)
    } catch (error) {
      setInstallError(error instanceof Error ? error.message : String(error))
    } finally {
      setBusyAction(null)
    }
  }

  const handleUninstallCli = async () => {
    if (busyAction !== null) return
    setBusyAction("uninstall")
    setInstallError(null)
    try {
      const updated = await uninstallCli()
      setInfo(updated)
    } catch (error) {
      setInstallError(error instanceof Error ? error.message : String(error))
    } finally {
      setBusyAction(null)
    }
  }

  const isZh = i18n.language.toLowerCase().startsWith("zh")
  const setupPrompt = info ? (isZh ? info.setupPromptZh : info.setupPromptEn) : ""

  const cliSubtitle = info
    ? info.cliInstalled && info.cliInPath
      ? t("settings.agent.cliSubtitleInstalled")
      : info.cliInstalled
        ? t("settings.agent.cliSubtitlePathPending")
        : info.cliBinaryExists
          ? t("settings.agent.cliSubtitleNotInstalled")
          : t("settings.agent.cliSubtitleUnavailable")
    : t("settings.agent.cliSubtitleUnavailable")

  const cliTooltip = info?.cliInstalled ? info.installedCliPath : info?.cliBinaryPath
  const showPathHelper = Boolean(info?.cliInstalled && !info.cliInPath)
  const isWindowsPath = info?.installedCliPath.includes("\\") ?? false
  const pathExportSnippet = isWindowsPath
    ? "%LOCALAPPDATA%\\DraftWhisper\\bin"
    : 'export PATH="$HOME/.local/bin:$PATH"'

  const cliInfoContent = (
    <div>
      <strong>{t("settings.agent.cliLabel")}</strong>
      <p className="dw-agent-status-line" title={cliTooltip}>
        {info?.cliInstalled && (
          <span className={`dw-agent-status-dot ${info.cliInPath ? "is-active" : "is-pending"}`} />
        )}
        {cliSubtitle}
      </p>
    </div>
  )

  const cliActionButton = info?.cliInstalled ? (
    <button
      type="button"
      className="dw-agent-action-link is-muted-danger"
      disabled={busyAction !== null}
      onClick={() => void handleUninstallCli()}
    >
      <Trash size={13} strokeWidth={2} trigger="auto" />
      {busyAction === "uninstall"
        ? t("settings.agent.uninstallingCli")
        : t("settings.agent.uninstallCli")}
    </button>
  ) : (
    <button
      type="button"
      className="dw-agent-action-link"
      disabled={!info?.cliBinaryExists || busyAction !== null}
      onClick={() => void handleInstallCli()}
    >
      <Download size={13} strokeWidth={2} trigger="auto" />
      {busyAction === "install"
        ? t("settings.agent.installingCli")
        : t("settings.agent.installCli")}
    </button>
  )

  return (
    <section className="dw-settings-section" aria-labelledby="agent-integration-title">
      <div className="dw-settings-section-heading">
        <div>
          <h2 id="agent-integration-title">{t("settings.agent.title")}</h2>
        </div>
      </div>

      <div className="dw-preference-card dw-agent-card">
        {showPathHelper ? (
          <div className="dw-preference-row dw-agent-row-stack">
            <div className="dw-agent-row-header">
              {cliInfoContent}
              {cliActionButton}
            </div>
            <div className="dw-agent-path-helper">
              <span className="dw-agent-path-label">{t("settings.agent.pathConfigHint")}</span>
              <div className="dw-agent-command-box dw-agent-command-box-compact">
                <code className="dw-agent-command-text" title={pathExportSnippet}>
                  {pathExportSnippet}
                </code>
                <button
                  type="button"
                  className={`dw-agent-icon-btn ${copiedSlot === "path" ? "is-copied" : ""}`}
                  onClick={() => void copyText("path", pathExportSnippet)}
                  aria-label={
                    copiedSlot === "path" ? t("settings.agent.copied") : t("settings.agent.copy")
                  }
                  title={
                    copiedSlot === "path" ? t("settings.agent.copied") : t("settings.agent.copy")
                  }
                >
                  {copiedSlot === "path" ? (
                    <Check size={13} strokeWidth={2} trigger="auto" />
                  ) : (
                    <Copy size={13} strokeWidth={2} trigger="auto" />
                  )}
                </button>
              </div>
            </div>
          </div>
        ) : (
          <div className="dw-preference-row">
            {cliInfoContent}
            {cliActionButton}
          </div>
        )}

        <div className="dw-preference-row">
          <div>
            <strong>{t("settings.agent.agentSetup")}</strong>
            <p>{t("settings.agent.agentSetupHint")}</p>
          </div>
          <button
            type="button"
            className="dw-agent-action-link"
            disabled={!setupPrompt}
            onClick={() => void copyText("prompt", setupPrompt)}
          >
            {copiedSlot === "prompt" ? (
              <>
                <Check size={13} strokeWidth={2} trigger="auto" />
                {t("settings.agent.copied")}
              </>
            ) : (
              <>
                <Copy size={13} strokeWidth={2} trigger="auto" />
                {t("settings.agent.copyPrompt")}
              </>
            )}
          </button>
        </div>

        {installError && (
          <div className="dw-preference-row">
            <p className="dw-agent-error-text" role="alert">
              {installError}
            </p>
          </div>
        )}
      </div>
    </section>
  )
}
