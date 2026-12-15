import { AudioLines } from "kubai-icons-react/line"

// 应用图标 — 音频波形竖线
interface AppIconProps {
  className?: string
}

export function AppIcon({ className }: AppIconProps) {
  return (
    <AudioLines
      className={className ?? "dw-app-icon"}
      size={18}
      strokeWidth={2}
      trigger="auto"
      aria-hidden="true"
    />
  )
}
