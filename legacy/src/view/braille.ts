import { type Frame, type Rect, text } from "tui"
import { AMBER, colorInk, GREEN, RED } from "./palette.ts"
import { mix } from "../core/color.ts"

const brailleBase = 0x2800
const leftDots = [0x40, 0x04, 0x02, 0x01]
const rightDots = [0x80, 0x20, 0x10, 0x08]
const dotsPerRow = 4

function dotHeight(value: number, ceiling: number, rows: number): number {
  if (ceiling <= 0 || value <= 0) return 0
  return Math.min(rows * dotsPerRow, Math.round((value / ceiling) * rows * dotsPerRow))
}

function columnBits(dots: number, row: number, rows: number, bits: number[]): number {
  const fromBottom = (rows - 1 - row) * dotsPerRow
  const filled = Math.max(0, Math.min(dotsPerRow, dots - fromBottom))
  return bits.slice(0, filled).reduce((sum, bit) => sum | bit, 0)
}

/** Braille dot bits per cell, top row first; each cell holds two values side by side. */
export function brailleBits(values: readonly number[], ceiling: number, rows: number): number[][] {
  const cells = Math.ceil(values.length / 2)
  return Array.from({ length: rows }, (_, row) =>
    Array.from({ length: cells }, (_, cell) => {
      const left = dotHeight(values[cell * 2] ?? 0, ceiling, rows)
      const right = dotHeight(values[cell * 2 + 1] ?? 0, ceiling, rows)
      return columnBits(left, row, rows, leftDots) | columnBits(right, row, rows, rightDots)
    }),
  )
}

export const brailleGlyph = (bits: number) => (bits === 0 ? " " : String.fromCharCode(brailleBase + bits))

export function brailleColumns(values: readonly number[], ceiling: number, rows: number): string[] {
  return brailleBits(values, ceiling, rows).map((line) => line.map(brailleGlyph).join(""))
}

export function heatColor(share: number): number {
  return share <= 0.5 ? mix(GREEN, AMBER, share * 2) : mix(AMBER, RED, (share - 0.5) * 2)
}

export type BrailleOptions = { ceiling: number; color?: number | ((share: number) => number) }

function cellShare(values: readonly number[], cell: number, row: number, ceiling: number, rows: number): number {
  const highest = Math.max(dotHeight(values[cell * 2] ?? 0, ceiling, rows), dotHeight(values[cell * 2 + 1] ?? 0, ceiling, rows))
  const cellTop = (rows - row) * dotsPerRow
  return Math.min(highest, cellTop) / (rows * dotsPerRow)
}

export function drawBraille(frame: Frame, rect: Rect, values: readonly number[], options: BrailleOptions): void {
  if (rect.columns <= 0 || rect.rows <= 0) return
  const shown = values.slice(-rect.columns * 2)
  const padded = shown.length % 2 === 1 ? [0, ...shown] : shown
  const lines = brailleColumns(padded, options.ceiling, rect.rows)
  const paint = options.color ?? heatColor
  lines.forEach((line, row) => {
    const x = rect.x + rect.columns - line.length
    for (let cell = 0; cell < line.length; cell++) {
      const glyph = line[cell] ?? " "
      if (glyph === " ") continue
      const color = typeof paint === "number" ? paint : paint(cellShare(padded, cell, row, options.ceiling, rect.rows))
      text(frame, x + cell, rect.y + row, glyph, colorInk(frame, color))
    }
  })
}
