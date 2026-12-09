import { center, type Frame, paint, type Rect, text } from "tui"
import { displayName } from "../core/greeting.ts"
import type { State, Tab } from "../state.ts"
import { drawAi } from "./ai.ts"
import { beginClicks } from "./clicks.ts"
import { drawHeader } from "./header.ts"
import { drawHintBar } from "./hints.ts"
import { beginHover, drawTip } from "./hover.ts"
import { drawOverview } from "./overview.ts"
import { type Inks, inksFor } from "./palette.ts"
import { beginPixels } from "./pixels.ts"
import { drawSystem } from "./system.ts"

export const minColumns = 60
export const minRows = 16
const tooSmall = `hometop needs at least ${minColumns}×${minRows}`

type TabView = (frame: Frame, rect: Rect, state: State, look: Inks) => void

export const tabViews: TabView[] = [drawOverview, drawSystem, drawAi]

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
  beginHover()
  beginClicks()
  const name = displayName(state.owner, state.github.calendar?.login ?? null)
  const select = (tab: number) => {
    state.tab = tab as Tab
  }
  drawHeader(frame, { x: 0, y: 0, columns, rows: 1 }, state.tab, state.now, name, look, select)
  const body = { x: 0, y: 1, columns, rows: rows - 2 }
  tabViews[state.tab]?.(frame, body, state, look)
  drawHintBar(frame, { x: 0, y: rows - 1, columns, rows: 1 }, state, [], look)
  drawTip(frame, look)
}
