import { type Frame, type Rect, setCell } from "tui"
import { WHITE } from "./palette.ts"

const UPPER_HALF = 0x2580
const PIXELS_PER_ROW = 2

let pixels = new Uint32Array(0)
let across = 0
let down = 0

export function beginPixels(frame: Frame): void {
  const { columns, rows } = frame.rect
  if (across !== columns || down !== rows * PIXELS_PER_ROW) {
    across = columns
    down = rows * PIXELS_PER_ROW
    pixels = new Uint32Array(across * down)
  }
  pixels.fill(0)
}

export function block(left: number, top: number, right: number, bottom: number, color: number): void {
  for (let y = Math.max(0, top); y < Math.min(down, bottom); y++) {
    for (let x = Math.max(0, left); x < Math.min(across, right); x++) pixels[y * across + x] = color
  }
}

export function fillCells(rect: Rect, color: number): void {
  block(rect.x, rect.y * PIXELS_PER_ROW, rect.x + rect.columns, (rect.y + rect.rows) * PIXELS_PER_ROW, color)
}

export function flush(frame: Frame, rect: Rect): void {
  for (let row = rect.y; row < rect.y + rect.rows; row++) {
    for (let column = rect.x; column < rect.x + rect.columns; column++) {
      const at = row * PIXELS_PER_ROW * across + column
      setCell(frame.cells, column, row, UPPER_HALF, frame.styles.rgb((pixels[at] ?? 0) & WHITE, (pixels[at + across] ?? 0) & WHITE))
    }
  }
}
