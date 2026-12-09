import { center, type Frame, paint, type Rect, text } from "tui"
import { displayName } from "../core/greeting.ts"
import { hiddenBoxes, type State, type Tab, tabSpec } from "../state.ts"
import { boxIds } from "../tabs.ts"
import { aiBoxes } from "./ai.ts"
import { type BoxView, layoutBoxes } from "./boxes.ts"
import { beginClicks } from "./clicks.ts"
import { drawHeader } from "./header.ts"
import { drawHintBar } from "./hints.ts"
import { drawMenu } from "./menu.ts"
import { beginHover, drawTip, tipShown } from "./hover.ts"
import { overviewBoxes } from "./overview.ts"
import { type Inks, inksFor } from "./palette.ts"
import { beginPixels } from "./pixels.ts"
import { invalidateStill, keepStill, restoreStill } from "./still.ts"
import { systemBoxes } from "./system.ts"
import { beginWallpaper, drawWallpaper, wallpaperMinRows, wantsWallpaper } from "./wallpaper.ts"

export const minColumns = 60
export const minRows = 16
const tooSmall = `hometop needs at least ${minColumns}×${minRows}`

type TabBoxes = (frame: Frame, state: State, look: Inks) => Record<string, BoxView>

const tabBoxes: TabBoxes[] = [overviewBoxes, systemBoxes, aiBoxes]
const emptyBox = { minRows: 0, minColumns: 0, rows: 0 }
const allHidden = "every box is hidden · press its number to show it"

function drawBoxes(frame: Frame, area: Rect, state: State, look: Inks): { dropped: string[]; wallpaper: Rect | null } {
  const views = tabBoxes[state.tab]?.(frame, state, look) ?? {}
  const spec = tabSpec(state)
  const filler = wantsWallpaper(state) ? { before: spec.wallpaperBefore, minRows: wallpaperMinRows } : undefined
  const sizer = (id: string, columns: number) => views[id]?.size(columns) ?? emptyBox
  const { placed, dropped, filler: wallpaper } = layoutBoxes(area, spec.rows, spec.drop, hiddenBoxes(state), sizer, filler)
  const ids = boxIds(state.tab)
  for (const { id, rect } of placed) views[id]?.draw(rect, ids.indexOf(id) + 1)
  if (wallpaper) drawWallpaper(frame, wallpaper, state, look)
  if (placed.length === 0) {
    const line = center(area, Math.min(area.columns, allHidden.length), 1)
    text(frame, line.x, line.y, allHidden, look.hintText)
  }
  return { dropped, wallpaper }
}

export function drawApp(frame: Frame, state: State): void {
  const look = inksFor(frame)
  const still = restoreStill(frame)
  if (still) {
    drawWallpaper(frame, still, state, look)
    return
  }
  paint(frame, frame.rect, look.screen)
  const { columns, rows } = frame.rect
  beginHover()
  beginClicks()
  beginWallpaper()
  if (columns < minColumns || rows < minRows) {
    const box = center(frame.rect, Math.min(columns, tooSmall.length), 1)
    text(frame, box.x, box.y, tooSmall, look.screen)
    return
  }
  beginPixels(frame)
  const name = displayName(state.owner, state.github.calendar?.login ?? null)
  const select = (tab: number) => {
    state.tab = tab as Tab
  }
  drawHeader(frame, { x: 0, y: 0, columns, rows: 1 }, state.tab, state.now, name, look, select)
  const { dropped, wallpaper } = drawBoxes(frame, { x: 1, y: 1, columns: columns - 2, rows: rows - 2 }, state, look)
  drawHintBar(frame, { x: 0, y: rows - 1, columns, rows: 1 }, state, dropped, look)
  if (state.menu) {
    drawMenu(frame, state, look)
    beginWallpaper()
  } else drawTip(frame, look)
  if (wallpaper && !state.menu && !tipShown()) keepStill(frame, wallpaper)
  else invalidateStill()
}
