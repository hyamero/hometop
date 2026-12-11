import { drawBox, type Frame, type Key, paint, type Rect, text, widthOf } from "tui"
import { ink, type Inks, RAISED } from "./palette.ts"

export type TipLine = { label: string; value: string; color?: number }
export type Tip = { title: string; lines: TipLine[] }

let current: Tip | null = null

export function beginHover(): void {
  current = null
}

export function pointerIn(frame: Frame, rect: Rect): { x: number; y: number } | null {
  const { x, y } = frame.pointer
  const inside = x >= rect.x && x < rect.x + rect.columns && y >= rect.y && y < rect.y + rect.rows
  return inside ? { x, y } : null
}

/** A pointer move must redraw, so tips follow the pointer. */
export const isPointerMove = (key: Key) => key.mouse?.action === "move"

export const tipShown = () => current !== null

export function showTip(tip: Tip): void {
  current = tip
}

const dotWidth = 2
const labelGap = 3

function tipWidth(tip: Tip): number {
  const lineWidths = tip.lines.map((line) => (line.color === undefined ? 0 : dotWidth) + widthOf(line.label) + labelGap + widthOf(line.value))
  return Math.max(widthOf(tip.title), ...lineWidths) + 4
}

function placeBeside(pointer: number, size: number, screen: number, gap: number, floor: number): number {
  const after = pointer + gap
  if (after + size <= screen) return after
  return Math.max(floor, Math.min(screen - size, pointer - gap - size + 1))
}

export function drawTip(frame: Frame, look: Inks): void {
  const tip = current
  if (!tip) return
  const columns = Math.min(frame.rect.columns, tipWidth(tip))
  const rows = Math.min(frame.rect.rows, tip.lines.length + 3)
  const box = {
    x: placeBeside(frame.pointer.x, columns, frame.rect.columns, 2, 0),
    y: placeBeside(frame.pointer.y, rows, frame.rect.rows, 1, 0),
    columns,
    rows,
  }
  paint(frame, box, look.tipText)
  const inner = drawBox(frame.cells, box, { border: "rounded", style: look.tipBorder })
  const area = { ...inner, x: inner.x + 1, columns: inner.columns - 2 }
  text(frame, area.x, area.y, tip.title, look.tipBold, area)
  tip.lines.forEach((line, index) => {
    const y = area.y + 1 + index
    let x = area.x
    if (line.color !== undefined) x = text(frame, x, y, "● ", ink(frame, line.color, RAISED), area)
    text(frame, x, y, line.label, look.tipMuted, area)
    text(frame, area.x + area.columns - widthOf(line.value), y, line.value, look.tipText, area)
  })
}
