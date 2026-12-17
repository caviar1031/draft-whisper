import {
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Minus,
  PencilLine,
  Plus,
  Star,
  Trash,
  X,
} from "kubai-icons-react/line"
import { useMemo, useState } from "react"
import { useTranslation } from "react-i18next"
import { ModalLayer } from "@/components/ui/modal-layer"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Select } from "@/components/ui/select"
import i18n from "@/i18n"
import { countApiConfigReferences, reassignApiConfigReferences } from "@/stores/project-store"
import { useSettingsStore } from "@/stores/settings-store"
import type { ApiConfig } from "@/types/api-config"
import type { LanguagePreference, ThemePreference } from "@/types/settings"
import type { ProviderId } from "@/types/tts"
import { createApiConfig, PROVIDERS, TTS_MODES } from "@/utils/provider-catalog"
import { MAX_CONCURRENCY, MIN_CONCURRENCY, resolveLanguage } from "@/utils/settings-validation"
import { AboutSection } from "./about-section"
import { AgentIntegrationSection } from "./agent-integration-section"
import { ApiConfigEditor } from "./api-config-editor"
import { VoiceLibrarySection } from "./voice-library-section"

interface EditorState {
  config: ApiConfig
  isNew: boolean
}

function generateApiConfigId(): string {
  return `api_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`
}

export function SettingsPage() {
  const { t } = useTranslation()
  const settings = useSettingsStore()
  const [expandedId, setExpandedId] = useState<string | null>(null)
  const [editor, setEditor] = useState<EditorState | null>(null)
  const [providerPickerOpen, setProviderPickerOpen] = useState(false)
  const configs = useMemo(
    () => [...settings.apiConfigs].sort((a, b) => a.createdAt - b.createdAt),
    [settings.apiConfigs],
  )

  const handleLanguageChange = (language: LanguagePreference) => {
    settings.setLanguage(language)
    void i18n.changeLanguage(resolveLanguage(language))
  }

  const handleThemeChange = (theme: ThemePreference) => {
    settings.setTheme(theme)
  }

  const handleAdd = () => {
    setProviderPickerOpen(true)
  }

  const handleProviderSelect = (provider: ProviderId) => {
    setProviderPickerOpen(false)
    setEditor({
      config: createApiConfig(generateApiConfigId(), Date.now(), provider),
      isNew: true,
    })
  }

  const handleDelete = async (config: ApiConfig) => {
    const references = await countApiConfigReferences(config.id)
    const remaining = settings.apiConfigs.filter((item) => item.id !== config.id)
    const messageKey =
      remaining.length > 0 ? "settings.deleteConfirm" : "settings.deleteLastConfirm"
    if (!window.confirm(t(messageKey, { name: config.name, references }))) return
    try {
      const replacement = await settings.deleteApiConfig(config.id)
      await reassignApiConfigReferences(config.id, replacement)
      if (expandedId === config.id) setExpandedId(null)
    } catch (error) {
      window.alert(error instanceof Error ? error.message : String(error))
    }
  }

  return (
    <div className="dw-settings-page">
      <header className="dw-settings-page-header">
        <div>
          <h1 className="dw-settings-page-title">{t("settings.title")}</h1>
          <p className="dw-settings-page-subtitle">{t("settings.subtitle")}</p>
        </div>
      </header>

      <ScrollArea as="main" className="dw-settings-content">
        <SettingsSection title={t("settings.general")}>
          <div className="dw-preference-row">
            <div>
              <strong>{t("settings.language")}</strong>
            </div>
            <Select
              value={settings.language}
              ariaLabel={t("settings.language")}
              className="is-compact"
              options={[
                { value: "system", label: t("settings.languageSystem") },
                { value: "zh-CN", label: t("settings.languageChinese") },
                { value: "en", label: t("settings.languageEnglish") },
              ]}
              onValueChange={handleLanguageChange}
            />
          </div>
          <div className="dw-preference-row">
            <div>
              <strong>{t("settings.theme")}</strong>
            </div>
            <Select
              value={settings.theme}
              ariaLabel={t("settings.theme")}
              className="is-compact"
              options={[
                { value: "system", label: t("settings.themeSystem") },
                { value: "light", label: t("settings.themeLight") },
                { value: "dark", label: t("settings.themeDark") },
              ]}
              onValueChange={handleThemeChange}
            />
          </div>
        </SettingsSection>

        <SettingsSection title={t("settings.generation")}>
          <div className="dw-preference-row">
            <div>
              <strong>{t("settings.concurrency")}</strong>
              <p>{t("settings.concurrencyHint")}</p>
            </div>
            <div className="dw-stepper">
              <button
                type="button"
                onClick={() => settings.setConcurrency(settings.concurrency - 1)}
                disabled={settings.concurrency <= MIN_CONCURRENCY}
              >
                <Minus size={13} trigger="auto" />
              </button>
              <output aria-label={t("settings.concurrency")}>{settings.concurrency}</output>
              <button
                type="button"
                onClick={() => settings.setConcurrency(settings.concurrency + 1)}
                disabled={settings.concurrency >= MAX_CONCURRENCY}
              >
                <Plus size={13} trigger="auto" />
              </button>
            </div>
          </div>
        </SettingsSection>

        <VoiceLibrarySection />

        <AgentIntegrationSection />

        <section className="dw-settings-section" aria-labelledby="models-api-title">
          <div className="dw-settings-section-heading dw-models-section-heading">
            <div>
              <h2 id="models-api-title">{t("settings.models")}</h2>
            </div>
            <button type="button" className="dw-primary-btn dw-add-model-btn" onClick={handleAdd}>
              <Plus size={13} trigger="auto" /> {t("settings.addModel")}
            </button>
          </div>

          {configs.length === 0 ? (
            <div className="dw-api-empty-state">
              <CircleAlert size={20} trigger="auto" />
              <strong>{t("settings.emptyTitle")}</strong>
              <p>{t("settings.emptyDesc")}</p>
              <button type="button" className="dw-pill-btn" onClick={handleAdd}>
                <Plus size={12} trigger="auto" /> {t("settings.addModel")}
              </button>
            </div>
          ) : (
            <div className="dw-api-config-list">
              {configs.map((config) => {
                const expanded = expandedId === config.id
                const enabled = TTS_MODES.filter((mode) => config.capabilities[mode].enabled)
                return (
                  <article className="dw-api-config-card" key={config.id}>
                    <div className="dw-api-config-summary">
                      <button
                        type="button"
                        className="dw-api-expand-btn"
                        onClick={() => setExpandedId(expanded ? null : config.id)}
                        aria-label={t(expanded ? "settings.collapse" : "settings.expand")}
                        aria-expanded={expanded}
                      >
                        <span
                          className={expanded ? "dw-api-expand-icon is-open" : "dw-api-expand-icon"}
                          aria-hidden="true"
                        >
                          <ChevronDown size={16} trigger="none" />
                        </span>
                      </button>
                      <div className="dw-provider-icon" aria-hidden="true">
                        <span>{PROVIDERS[config.provider].shortLabel}</span>
                      </div>
                      <div className="dw-api-config-name">
                        <div>
                          <strong>{config.name}</strong>
                          {settings.defaultApiConfigId === config.id && (
                            <span className="dw-default-badge">{t("common.default")}</span>
                          )}
                        </div>
                        <span>
                          {t(`settings.providers.${config.provider}`)} ·{" "}
                          {t("settings.capabilities", { count: enabled.length })}
                        </span>
                      </div>
                      <button
                        type="button"
                        className="dw-icon-action"
                        onClick={() => setEditor({ config, isNew: false })}
                        aria-label={t("common.edit")}
                      >
                        <PencilLine size={13} trigger="auto" />
                      </button>
                      <button
                        type="button"
                        className="dw-icon-action is-danger"
                        onClick={() => void handleDelete(config)}
                        aria-label={t("common.delete")}
                      >
                        <Trash size={13} trigger="auto" />
                      </button>
                    </div>

                    {expanded && (
                      <div className="dw-api-config-details">
                        <div className="dw-api-config-url">{config.baseUrl}</div>
                        {enabled.map((mode) => (
                          <div className="dw-api-mapping-row" key={mode}>
                            <span>{t(`settings.modes.${mode}`)}</span>
                          </div>
                        ))}
                        {settings.defaultApiConfigId !== config.id && (
                          <button
                            type="button"
                            className="dw-pill-btn dw-set-default-btn"
                            onClick={() => settings.setDefaultApiConfig(config.id)}
                          >
                            <Star size={11} trigger="auto" /> {t("settings.setDefault")}
                          </button>
                        )}
                      </div>
                    )}
                  </article>
                )
              })}
            </div>
          )}
        </section>

        <AboutSection />
      </ScrollArea>

      {providerPickerOpen && (
        <ProviderPicker
          onCancel={() => setProviderPickerOpen(false)}
          onSelect={handleProviderSelect}
        />
      )}

      {editor && (
        <ApiConfigEditor
          config={editor.config}
          isNew={editor.isNew}
          existingApiKey={settings.apiKeys[editor.config.id] ?? ""}
          onCancel={() => setEditor(null)}
          onSave={async (config, apiKey) => {
            await settings.saveApiConfig(config, apiKey)
            setEditor(null)
          }}
        />
      )}
    </div>
  )
}

function ProviderPicker({
  onCancel,
  onSelect,
}: {
  onCancel: () => void
  onSelect: (provider: ProviderId) => void
}) {
  const { t } = useTranslation()

  return (
    <ModalLayer onClose={onCancel}>
      <ModalLayer.Panel
        className="dw-api-editor dw-provider-picker dw-resource-compact-editor"
        aria-labelledby="provider-picker-title"
      >
        <header className="dw-api-editor-header">
          <div>
            <h2 id="provider-picker-title">{t("settings.providerPicker.title")}</h2>
            <p>{t("settings.providerPicker.description")}</p>
          </div>
          <button
            type="button"
            className="dw-settings-close"
            onClick={onCancel}
            aria-label={t("common.close")}
          >
            <X size={16} strokeWidth={2} trigger="auto" />
          </button>
        </header>

        <ScrollArea className="dw-api-editor-body">
          <div className="dw-provider-picker-options">
            {Object.values(PROVIDERS).map((provider) => (
              <button
                type="button"
                className="dw-provider-picker-option"
                key={provider.id}
                onClick={() => onSelect(provider.id)}
              >
                <span className="dw-provider-picker-icon" aria-hidden="true">
                  {provider.shortLabel}
                </span>
                <span className="dw-provider-picker-copy">
                  <strong>{t(`settings.providers.${provider.id}`)}</strong>
                  <span>{t(`settings.providerPicker.providers.${provider.id}`)}</span>
                </span>
                <ChevronRight size={15} trigger="auto" aria-hidden="true" />
              </button>
            ))}
          </div>
        </ScrollArea>
      </ModalLayer.Panel>
    </ModalLayer>
  )
}

function SettingsSection({
  title,
  description,
  children,
}: {
  title: string
  description?: string
  children: React.ReactNode
}) {
  return (
    <section className="dw-settings-section">
      <div className="dw-settings-section-heading">
        <div>
          <h2>{title}</h2>
          {description && <p>{description}</p>}
        </div>
      </div>
      <div className="dw-preference-card">{children}</div>
    </section>
  )
}
