import { Check, Copy } from "lucide-react"
import { useEffect, useState } from "react"
import { useTranslation } from "react-i18next"
import { getMcpInfo, isTauriRuntime, type McpConnectionInfo } from "@/services/core"

type CopySlot = "url" | "prompt"

export function McpIntegrationSection() {
  const { t, i18n } = useTranslation()
  const [info, setInfo] = useState<McpConnectionInfo | null>(null)
  const [copiedSlot, setCopiedSlot] = useState<CopySlot | null>(null)

  useEffect(() => {
    if (!isTauriRuntime()) return
    void getMcpInfo()
      .then(setInfo)
      .catch((error) => console.error("Failed to load MCP connection info:", error))
  }, [])

  const copyText = async (slot: CopySlot, text: string) => {
    if (!text) return
    try {
      await navigator.clipboard.writeText(text)
      setCopiedSlot(slot)
      setTimeout(() => setCopiedSlot((cur) => (cur === slot ? null : cur)), 1600)
    } catch (error) {
      console.error("Failed to copy MCP info:", error)
    }
  }

  const serverUrl = info?.httpUrl ?? "http://127.0.0.1:19879/mcp"
  const isZh = i18n.language.toLowerCase().startsWith("zh")
  const setupPrompt = info ? (isZh ? info.setupPromptZh : info.setupPromptEn) : ""

  return (
    <section className="dw-settings-section" aria-labelledby="mcp-integration-title">
      <div className="dw-settings-section-heading">
        <div>
          <h2 id="mcp-integration-title">{t("settings.mcp.title")}</h2>
        </div>
      </div>

      <div className="dw-preference-card dw-mcp-card">
        <div className="dw-preference-row dw-mcp-row-stack">
          <div className="dw-mcp-row-header">
            <strong>{t("settings.mcp.serverUrl")}</strong>
            <span
              className={`dw-mcp-status-dot ${info?.httpUrl ? "is-active" : ""}`}
              title={info?.httpUrl ? t("settings.mcp.syncActive") : t("settings.mcp.syncStandby")}
            />
          </div>
          <div className="dw-mcp-command-box">
            <code className="dw-mcp-command-text" title={serverUrl}>
              {serverUrl}
            </code>
            <button
              type="button"
              className={`dw-mcp-icon-btn ${copiedSlot === "url" ? "is-copied" : ""}`}
              onClick={() => void copyText("url", serverUrl)}
              aria-label={
                copiedSlot === "url" ? t("settings.mcp.copied") : t("settings.mcp.copyConfig")
              }
              title={copiedSlot === "url" ? t("settings.mcp.copied") : t("settings.mcp.copyConfig")}
            >
              {copiedSlot === "url" ? <Check size={13} /> : <Copy size={13} />}
            </button>
          </div>
        </div>

        <div className="dw-preference-row">
          <strong>{t("settings.mcp.agentSetup")}</strong>
          <button
            type="button"
            className="dw-mcp-action-link"
            disabled={!setupPrompt}
            onClick={() => void copyText("prompt", setupPrompt)}
          >
            {copiedSlot === "prompt" ? (
              <>
                <Check size={13} />
                {t("settings.mcp.copied")}
              </>
            ) : (
              <>
                <Copy size={13} />
                {t("settings.mcp.copyPrompt")}
              </>
            )}
          </button>
        </div>
      </div>
    </section>
  )
}
