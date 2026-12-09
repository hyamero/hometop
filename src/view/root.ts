import { center, type Frame, paint, type Rect, text } from "tui"
import type { State } from "../state.ts"
import { drawHeader } from "./header.ts"
import { drawOverview } from "./overview.ts"
import { type Inks, inksFor } from "./palette.ts"
import { beginPixels } from "./pixels.ts"

export const minColumns = 60
export const minRows = 16
const tooSmall = `hometop needs at least ${minColumns}×${minRows}`

type TabView = (frame: Frame, rect: Rect, state: State, look: Inks) => void

const placeholder =
  (name: string): TabView =>
  (frame, rect, _state, look) =>
    text(frame, rect.x + 1, rect.y, name, look.muted)

export const tabViews: TabView[] = [drawOverview, placeholder("System"), placeholder("AI"), placeholder("GitHub")]

export function drawApp(frame: Frame, state: State): void {
  const look = inksFor(frame)
  paint(frame, frame.rect, look.screen)
  const { columns, rows } = frame.rect
  if (columns < minColumns || rows < minRows) {
    const box = center(frame.rect, Math.min(columns, tooSmall.length), 1)
    text(frame, box.x, box.y, tooSmall, look.screen)
    return
  }
  beginPixels(frame)
  drawHeader(frame, { x: 0, y: 0, columns, rows: 1 }, state.tab, state.now, look)
  const body = { x: 0, y: 1, columns, rows: rows - 1 }
  tabViews[state.tab]?.(frame, body, state, look)
}
