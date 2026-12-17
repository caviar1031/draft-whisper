import { openUrl } from "@tauri-apps/plugin-opener"
import { ArrowUpRight, ChevronRight, X } from "kubai-icons-react/line"
import { useState } from "react"
import { useTranslation } from "react-i18next"
import { ModalLayer } from "@/components/ui/modal-layer"
import { ScrollArea } from "@/components/ui/scroll-area"
import { isTauriRuntime } from "@/services/core"

interface OpenSourceCredit {
  name: string
  license: string
  url: string
}

const PROJECT_GITHUB_URL = "https://github.com/caviar1031/draft-whisper"

const OPEN_SOURCE_CREDITS: readonly OpenSourceCredit[] = [
  { name: "Tauri", license: "Apache-2.0 / MIT", url: "https://github.com/tauri-apps/tauri" },
  { name: "React", license: "MIT", url: "https://github.com/facebook/react" },
  { name: "Kubai Icons", license: "MIT", url: "https://github.com/kubai087/kubai-icons" },
  { name: "Base UI", license: "MIT", url: "https://github.com/mui/base-ui" },
  { name: "Zustand", license: "MIT", url: "https://github.com/pmndrs/zustand" },
  { name: "Tailwind CSS", license: "MIT", url: "https://github.com/tailwindlabs/tailwindcss" },
  { name: "i18next", license: "MIT", url: "https://github.com/i18next/i18next" },
  { name: "pinyin-pro", license: "MIT", url: "https://github.com/zh-lx/pinyin-pro" },
  { name: "Tokio", license: "MIT", url: "https://github.com/tokio-rs/tokio" },
  { name: "reqwest", license: "Apache-2.0 / MIT", url: "https://github.com/seanmonstar/reqwest" },
  { name: "Serde", license: "Apache-2.0 / MIT", url: "https://github.com/serde-rs/serde" },
]

export function AboutSection() {
  const { t } = useTranslation()
  const [creditsOpen, setCreditsOpen] = useState(false)
  const [openError, setOpenError] = useState<string | null>(null)

  const openCreditsModal = () => {
    setOpenError(null)
    setCreditsOpen(true)
  }

  const closeCreditsModal = () => {
    setOpenError(null)
    setCreditsOpen(false)
  }

  const handleOpenUrl = async (url: string) => {
    setOpenError(null)
    try {
      if (isTauriRuntime()) {
        await openUrl(url)
      } else {
        window.open(url, "_blank", "noopener,noreferrer")
      }
    } catch (error) {
      console.error("Failed to open external URL:", url, error)
      setOpenError(t("settings.about.openLinkFailed"))
    }
  }

  return (
    <section className="dw-settings-section" aria-labelledby="about-section-title">
      <div className="dw-settings-section-heading">
        <div>
          <h2 id="about-section-title">{t("settings.about.title")}</h2>
        </div>
      </div>

      <div className="dw-preference-card">
        <div className="dw-preference-row">
          <div>
            <strong>DraftWhisper</strong>
            <p>{t("settings.about.versionLicense", { version: __APP_VERSION__ })}</p>
          </div>
          <button
            type="button"
            className="dw-agent-action-link"
            onClick={() => void handleOpenUrl(PROJECT_GITHUB_URL)}
          >
            {t("settings.about.github")}
            <ArrowUpRight size={13} strokeWidth={2} trigger="auto" />
          </button>
        </div>

        <div className="dw-preference-row">
          <div>
            <strong>{t("settings.about.openSource")}</strong>
          </div>
          <button type="button" className="dw-agent-action-link" onClick={openCreditsModal}>
            {t("settings.about.view")}
            <ChevronRight size={13} strokeWidth={2} trigger="auto" />
          </button>
        </div>

        {!creditsOpen && openError && (
          <div className="dw-preference-row">
            <p className="dw-agent-error-text" role="alert">
              {openError}
            </p>
          </div>
        )}
      </div>

      {creditsOpen && (
        <ModalLayer onClose={closeCreditsModal} closeOnBackdrop>
          <ModalLayer.Panel
            className="dw-api-editor dw-resource-compact-editor"
            aria-labelledby="open-source-credits-title"
          >
            <header className="dw-api-editor-header">
              <div>
                <h2 id="open-source-credits-title">{t("settings.about.openSource")}</h2>
              </div>
              <button
                type="button"
                className="dw-settings-close"
                aria-label={t("common.close")}
                onClick={closeCreditsModal}
              >
                <X size={16} strokeWidth={2} trigger="auto" />
              </button>
            </header>

            <ScrollArea className="dw-api-editor-body">
              {openError && (
                <p className="dw-agent-error-text" role="alert">
                  {openError}
                </p>
              )}
              <div className="dw-provider-picker-options">
                {OPEN_SOURCE_CREDITS.map((credit) => (
                  <button
                    key={credit.name}
                    type="button"
                    className="dw-provider-picker-option"
                    onClick={() => void handleOpenUrl(credit.url)}
                  >
                    <span className="dw-provider-picker-copy">
                      <strong>{credit.name}</strong>
                      <span>{credit.license}</span>
                    </span>
                    <ArrowUpRight size={14} strokeWidth={2} trigger="auto" aria-hidden="true" />
                  </button>
                ))}
              </div>
            </ScrollArea>
          </ModalLayer.Panel>
        </ModalLayer>
      )}
    </section>
  )
}
