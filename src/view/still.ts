import type { Frame, Rect } from "tui"

type Still = { columns: number; rows: number; chars: Uint32Array; styles: Uint32Array; widths: Uint8Array; clusters: string[]; wallpaper: Rect }

let still: Still | null = null
let wallpaperTick = false

/** The animation timer asks for a frame where only the wallpaper moves, so the boxes are not drawn again. */
export function requestWallpaperFrame(): void {
  wallpaperTick = true
}

/** New data, a key or the mouse: the next frame draws everything. */
export function invalidateStill(): void {
  still = null
}

export function keepStill(frame: Frame, wallpaper: Rect): void {
  const { cells } = frame
  still = {
    columns: cells.columns,
    rows: cells.rows,
    chars: cells.chars.slice(),
    styles: cells.styles.slice(),
    widths: cells.widths.slice(),
    clusters: cells.clusters.slice(),
    wallpaper,
  }
}

export function restoreStill(frame: Frame): Rect | null {
  const tick = wallpaperTick
  wallpaperTick = false
  const { cells } = frame
  if (!tick || !still || still.columns !== cells.columns || still.rows !== cells.rows) return null
  cells.chars.set(still.chars)
  cells.styles.set(still.styles)
  cells.widths.set(still.widths)
  cells.clusters.length = 0
  cells.clusters.push(...still.clusters)
  return still.wallpaper
}
