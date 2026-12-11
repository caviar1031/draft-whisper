export function createLineMirror(): HTMLDivElement {
  const mirror = document.createElement("div")
  mirror.setAttribute("aria-hidden", "true")
  Object.assign(mirror.style, {
    position: "fixed",
    left: "-10000px",
    top: "0",
    visibility: "hidden",
    pointerEvents: "none",
    contain: "layout style",
    boxSizing: "content-box",
    height: "auto",
    minHeight: "0",
    margin: "0",
    padding: "0",
    border: "0",
    overflow: "visible",
  })
  document.body.appendChild(mirror)
  return mirror
}

function createMirrorRow(): HTMLDivElement {
  const row = document.createElement("div")
  Object.assign(row.style, {
    display: "block",
    boxSizing: "border-box",
    width: "100%",
    margin: "0",
    padding: "0",
    border: "0",
    whiteSpace: "pre-wrap",
    overflowWrap: "break-word",
    wordBreak: "normal",
  })
  return row
}

export function measureLineTops(
  textarea: HTMLTextAreaElement,
  text: string,
  mirror: HTMLDivElement,
): number[] {
  const styles = getComputedStyle(textarea)
  const paddingTop = Number.parseFloat(styles.paddingTop) || 0
  const paddingLeft = Number.parseFloat(styles.paddingLeft) || 0
  const paddingRight = Number.parseFloat(styles.paddingRight) || 0
  const lineHeight = Number.parseFloat(styles.lineHeight) || 21
  const contentWidth = textarea.clientWidth - paddingLeft - paddingRight

  if (contentWidth <= 0) return []

  Object.assign(mirror.style, {
    width: `${contentWidth}px`,
    whiteSpace: "pre-wrap",
    overflowWrap: "break-word",
    wordBreak: "normal",
    font: styles.font,
    fontFamily: styles.fontFamily,
    fontSize: styles.fontSize,
    fontStyle: styles.fontStyle,
    fontWeight: styles.fontWeight,
    fontVariant: styles.fontVariant,
    fontStretch: styles.fontStretch,
    lineHeight: `${lineHeight}px`,
    letterSpacing: styles.letterSpacing,
    wordSpacing: styles.wordSpacing,
    textIndent: styles.textIndent,
    textTransform: styles.textTransform,
    textAlign: styles.textAlign,
    direction: styles.direction,
    tabSize: styles.tabSize,
  })

  const lines = text.split("\n")
  while (mirror.childElementCount < lines.length) {
    mirror.appendChild(createMirrorRow())
  }
  while (mirror.childElementCount > lines.length) {
    mirror.lastElementChild?.remove()
  }

  for (const [index, line] of lines.entries()) {
    const row = mirror.children[index] as HTMLDivElement
    row.style.minHeight = `${lineHeight}px`
    row.textContent = line.length > 0 ? line : "\u200b"
  }

  const mirrorTop = mirror.getBoundingClientRect().top
  return Array.from(mirror.children, (row) => {
    return paddingTop + row.getBoundingClientRect().top - mirrorTop
  })
}

export function lineTopsAreEqual(current: number[], next: number[]): boolean {
  return (
    current.length === next.length &&
    current.every((value, index) => Math.abs(value - next[index]) < 0.1)
  )
}
