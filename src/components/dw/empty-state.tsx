// 空状态 — 无脚本时的占位提示，取自 Empty State 设计稿

import { AudioWaveform } from "kubai-icons-react/line"
import { useTranslation } from "react-i18next"

export function EmptyState() {
  const { t } = useTranslation()
  return (
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        flex: 1,
        padding: "80px 32px",
        textAlign: "center",
      }}
    >
      <AudioWaveform
        size={48}
        strokeWidth={1.5}
        trigger="auto"
        style={{ color: "var(--text-400)", marginBottom: "20px" }}
        aria-hidden="true"
      />
      <p
        style={{
          fontSize: "15px",
          fontWeight: 500,
          color: "var(--text-500)",
          margin: "0 0 6px 0",
        }}
      >
        {t("app.emptyTitle")}
      </p>
      <p
        style={{
          fontSize: "13px",
          fontWeight: 400,
          color: "var(--text-400)",
          margin: 0,
        }}
      >
        {t("app.emptyDesc")}
      </p>
    </div>
  )
}
