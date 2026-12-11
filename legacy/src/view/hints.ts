import { type Frame, type Rect, text, widthOf } from "tui"
import { hiddenBoxes, type State, toggleBox } from "../state.ts"
import { boxIds, wallpaperBox } from "../tabs.ts"
import { onClick } from "./clicks.ts"
import { superscript } from "./frame.ts"
import type { Inks } from "./palette.ts"
import { wantsWallpaper } from "./wallpaper.ts"

const keyHints = [
  { key: "m", label: "menu" },
  { key: "?", label: "help" },
  { key: "tab", label: "next" },
  { key: "q", label: "quit" },
]
const gap = 2
const droppedMark = "⋯"

const hintWidth = (hint: { key: string; label: string }) => widthOf(hint.key) + 1 + widthOf(hint.label)

export function drawHintBar(frame: Frame, rect: Rect, state: State, dropped: readonly string[], look: Inks): void {
  const hidden = hiddenBoxes(state)
  let x = rect.x + 1
  boxIds(state.tab).forEach((id, index) => {
    if (id === wallpaperBox && !wantsWallpaper(state)) return
    const start = x
    const isHidden = hidden.has(id)
    x = text(frame, x, rect.y, superscript(index + 1), look.hintKey, rect)
    x = text(frame, x, rect.y, id, isHidden ? look.hintStruck : dropped.includes(id) ? look.hintDim : look.hintText, rect)
    if (dropped.includes(id) && !isHidden) x = text(frame, x, rect.y, droppedMark, look.hintDim, rect)
    onClick({ x: start, y: rect.y, columns: x - start, rows: 1 }, () => toggleBox(state, id))
    x += gap
  })
  const end = rect.x + rect.columns - 1
  for (let count = keyHints.length; count > 0; count--) {
    const shown = keyHints.slice(0, count)
    const width = shown.reduce((sum, hint) => sum + hintWidth(hint), 0) + gap * (shown.length - 1)
    if (end - width < x) continue
    let hx = end - width
    for (const hint of shown) {
      hx = text(frame, hx, rect.y, hint.key, look.hintKey)
      hx = text(frame, hx + 1, rect.y, hint.label, look.hintText) + gap
    }
    return
  }
}
