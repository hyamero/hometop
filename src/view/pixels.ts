import { type Frame, type Rect, setCell } from "tui"
import { WHITE } from "./palette.ts"

const UPPER_HALF = 0x2580
const LOWER_EIGHTHS = 0x2580
const SMOOTH = 0x1000000
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]

let pixels = new Uint32Array(0)
let across = 0
let down = 0
const edgeX = new Int32Array(4096)
const edgeY = new Float32Array(4096)
const edgeColor = new Uint32Array(4096)
const edgeAbove = new Uint32Array(4096)
let edgeCount = 0

/** Starts a picture two pixels per cell tall over the whole screen. */
export function beginPixels(frame: Frame): void {
  const { columns, rows } = frame.rect
  if (across !== columns || down !== rows * 2) {
    across = columns
    down = rows * 2
    pixels = new Uint32Array(across * down)
  }
  pixels.fill(0)
  edgeCount = 0
}

export function mix(from: number, to: number, share: number): number {
  const s = share <= 0 ? 0 : share >= 1 ? 1 : share
  const channel = (shift: number) => {
    const a = (from >> shift) & 255
    return Math.round(a + (((to >> shift) & 255) - a) * s) << shift
  }
  return channel(16) | channel(8) | channel(0)
}

function dot(x: number, y: number, color: number, alpha: number) {
  if (x < 0 || y < 0 || x >= across || y >= down || alpha <= 0) return
  const at = y * across + x
  pixels[at] = alpha >= 1 ? color : SMOOTH | mix((pixels[at] ?? 0) & WHITE, color, alpha)
}

export function block(left: number, top: number, right: number, bottom: number, color: number): void {
  for (let y = Math.max(0, top); y < Math.min(down, bottom); y++) {
    for (let x = Math.max(0, left); x < Math.min(across, right); x++) pixels[y * across + x] = color
  }
}

/** Fills a cell rect with a flat color in the picture. */
export function fillCells(rect: Rect, color: number): void {
  block(rect.x, rect.y * 2, rect.x + rect.columns, (rect.y + rect.rows) * 2, color)
}

/**
 * Draws `values` (newest last, one per pixel column, the last ones that fit) as a filled area in a
 * cell rect, scaled so `max` touches the top.
 */
export function curve(rect: Rect, values: readonly number[], max: number, color: number, fill = 0.35): void {
  const left = rect.x
  const top = rect.y * 2
  const height = rect.rows * 2
  const bottom = top + height
  const bright = mix(color, WHITE, 0.35)
  const shown = values.slice(-rect.columns)
  const offset = rect.columns - shown.length
  for (let index = 0; index < shown.length; index++) {
    const x = left + offset + index
    const share = max > 0 ? Math.max(0, Math.min(1, (shown[index] ?? 0) / max)) : 0
    const line = Math.max(top, Math.min(bottom - 0.25, bottom - share * height))
    const above = (pixels[Math.floor(line) * across + x] ?? 0) & WHITE
    for (let y = Math.floor(line); y < bottom; y++) {
      const under = y + 0.5 - line
      if (under <= 0) continue
      const depth = under / Math.max(1, bottom - line)
      dot(x, y, color, Math.min(0.96, fill * (1 - depth) ** 1.7 + 0.7 * Math.exp(-under / 1.3)))
    }
    if (edgeCount < edgeX.length) {
      edgeX[edgeCount] = x
      edgeY[edgeCount] = line
      edgeColor[edgeCount] = bright
      edgeAbove[edgeCount] = above
      edgeCount++
    }
  }
}

/** Writes the picture in `rect` to the cells, then the curves' edges an eighth of a cell fine. */
export function flush(frame: Frame, rect: Rect): void {
  for (let row = rect.y; row < rect.y + rect.rows; row++) {
    for (let column = rect.x; column < rect.x + rect.columns; column++) {
      const at = row * 2 * across + column
      const upper = pixels[at] ?? 0
      const lower = pixels[at + across] ?? 0
      const cell = ((row & 1) << 3) | (column & 3)
      const style = frame.styles.rgb(
        upper & WHITE,
        lower & WHITE,
        upper & SMOOTH ? ((BAYER[cell] ?? 0) + 0.5) / 16 : 0.5,
        lower & SMOOTH ? ((BAYER[cell + 4] ?? 0) + 0.5) / 16 : 0.5,
      )
      setCell(frame.cells, column, row, UPPER_HALF, style)
    }
  }
  const inside = (x: number, row: number) => x >= rect.x && x < rect.x + rect.columns && row >= rect.y && row < rect.y + rect.rows
  for (let index = 0; index < edgeCount; index++) {
    const x = edgeX[index] ?? 0
    const y = (edgeY[index] ?? 0) / 2
    const cell = Math.floor(y)
    const filled = Math.round((1 - (y - cell)) * 8)
    const row = filled > 0 ? cell : cell + 1
    if (!inside(x, row)) continue
    setCell(frame.cells, x, row, LOWER_EIGHTHS + (filled > 0 ? filled : 8), frame.styles.rgb(edgeColor[index] ?? 0, edgeAbove[index] ?? 0))
  }
}
