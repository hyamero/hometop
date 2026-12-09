import { type Frame, type Rect, setCell } from "tui"
import { WHITE } from "./palette.ts"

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

export function mix(from: number, to: number, share: number): number {
  const s = share <= 0 ? 0 : share >= 1 ? 1 : share
  const channel = (shift: number) => {
    const a = (from >> shift) & 255
    return Math.round(a + (((to >> shift) & 255) - a) * s) << shift
  }
  return channel(16) | channel(8) | channel(0)
}

export function block(left: number, top: number, right: number, bottom: number, color: number): void {
  for (let y = Math.max(0, top); y < Math.min(down, bottom); y++) {
    for (let x = Math.max(0, left); x < Math.min(across, right); x++) pixels[y * across + x] = color
  }
}

export function fillCells(rect: Rect, color: number): void {
  block(rect.x, rect.y * PIXELS_PER_ROW, rect.x + rect.columns, (rect.y + rect.rows) * PIXELS_PER_ROW, color)
}

function flushHalfBlocks(frame: Frame, rect: Rect): void {
  for (let row = rect.y; row < rect.y + rect.rows; row++) {
    for (let column = rect.x; column < rect.x + rect.columns; column++) {
      const at = row * PIXELS_PER_ROW * across + column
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
  flushHalfBlocks(frame, rect)
  flushCurveEdges(frame, rect)
}
