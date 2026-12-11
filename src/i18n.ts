import i18n from "i18next"
import { initReactI18next } from "react-i18next"
import en from "@/locales/en.json"
import zhCN from "@/locales/zh-CN.json"
import { getSystemLanguage } from "@/utils/settings-validation"

const resources = {
  "zh-CN": { translation: zhCN },
  en: { translation: en },
} as const

void i18n.use(initReactI18next).init({
  resources,
  lng: getSystemLanguage(),
  fallbackLng: "en",
  interpolation: { escapeValue: false },
})

export default i18n
