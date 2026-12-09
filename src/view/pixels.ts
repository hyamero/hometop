import { type Frame, type Rect, setCell } from "tui"
import { mix } from "../core/color.ts"
import { PANEL, WHITE } from "./palette.ts"

const UPPER_HALF = 0x2580
const LOWER_EIGHTH_BASE = 0x2580
const PIXELS_PER_ROW = 2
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

export function beginPixels(frame: Frame): void {
  const { columns, rows } = frame.rect
  if (across !== columns || down !== rows * PIXELS_PER_ROW) {
    across = columns
    down = rows * PIXELS_PER_ROW
    pixels = new Uint32Array(across * down)
  }
  pixels.fill(0)
  edgeCount = 0
}

export function block(left: number, top: number, right: number, bottom: number, color: number): void {
  for (let y = Math.max(0, top); y < Math.min(down, bottom); y++) {
    for (let x = Math.max(0, left); x < Math.min(across, right); x++) pixels[y * across + x] = color
  }
}

const painted = (pixel: number) => (pixel === 0 ? PANEL : pixel & WHITE)

/** A filled area under a series, newest value at the right: bright at its top edge, fading toward the base. */
export function area(rect: Rect, newestLast: readonly number[], ceiling: number, color: number): void {
  const top = rect.y * PIXELS_PER_ROW
  const bottom = top + rect.rows * PIXELS_PER_ROW
  const height = bottom - top
  const bright = mix(color, WHITE, 0.3)
  const visible = newestLast.slice(-rect.columns)
  const firstX = rect.x + rect.columns - visible.length
  for (let index = 0; index < visible.length; index++) {
    const share = ceiling > 0 ? Math.max(0, Math.min(1, (visible[index] ?? 0) / ceiling)) : 0
    if (share <= 0) continue
    const x = firstX + index
    const line = Math.max(top, Math.min(bottom - 0.25, bottom - share * height))
    const above = painted(pixels[Math.floor(line) * across + x] ?? 0)
    for (let y = Math.ceil(line); y < bottom; y++) {
      const at = y * across + x
      const depth = (y + 0.5 - line) / Math.max(1, bottom - line)
      pixels[at] = mix(painted(pixels[at] ?? 0), color, 0.18 + 0.72 * (1 - depth) ** 1.4) | SMOOTH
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

export function fillCells(rect: Rect, color: number): void {
  block(rect.x, rect.y * PIXELS_PER_ROW, rect.x + rect.columns, (rect.y + rect.rows) * PIXELS_PER_ROW, color)
}

function flushHalfBlocks(frame: Frame, rect: Rect, skipBlank: boolean): void {
  for (let row = rect.y; row < rect.y + rect.rows; row++) {
    for (let column = rect.x; column < rect.x + rect.columns; column++) {
      const at = row * PIXELS_PER_ROW * across + column
      const upper = pixels[at] ?? 0
      const lower = pixels[at + across] ?? 0
      if (skipBlank && upper === 0 && lower === 0) continue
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
}

function flushCurveEdges(frame: Frame, rect: Rect): void {
  const inside = (x: number, row: number) => x >= rect.x && x < rect.x + rect.columns && row >= rect.y && row < rect.y + rect.rows
  for (let index = 0; index < edgeCount; index++) {
    const x = edgeX[index] ?? 0
    const y = (edgeY[index] ?? 0) / PIXELS_PER_ROW
    const cell = Math.floor(y)
    const filled = Math.round((1 - (y - cell)) * 8)
    const row = filled > 0 ? cell : cell + 1
    if (!inside(x, row)) continue
    setCell(frame.cells, x, row, LOWER_EIGHTH_BASE + (filled > 0 ? filled : 8), frame.styles.rgb(edgeColor[index] ?? 0, edgeAbove[index] ?? 0))
  }
}

export function flush(frame: Frame, rect: Rect): void {
  flushHalfBlocks(frame, rect, false)
  flushCurveEdges(frame, rect)
}

/** Like `flush`, but leaves cells with no painted pixel alone, so a chart's grid shows above its areas. */
export function flushPainted(frame: Frame, rect: Rect): void {
  for (let row = rect.y; row < rect.y + rect.rows; row++) {
    for (let column = rect.x; column < rect.x + rect.columns; column++) {
      const upper = row * PIXELS_PER_ROW * across + column
      const lower = upper + across
      if ((pixels[upper] ?? 0) === 0 && (pixels[lower] ?? 0) === 0) continue
      if ((pixels[upper] ?? 0) === 0) pixels[upper] = PANEL
      if ((pixels[lower] ?? 0) === 0) pixels[lower] = PANEL
    }
  }
  flushHalfBlocks(frame, rect, true)
  flushCurveEdges(frame, rect)
}
