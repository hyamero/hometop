import { drawBox, type Frame, paint, type Rect, text, widthOf } from "tui"
import { onClick } from "./clicks.ts"
import type { Inks } from "./palette.ts"

export type Button = { label: string; hotkey?: string; onPress?: () => void }
export type BoxTitle = { number?: number; name: string; buttons?: Button[]; right?: string }

const raised = "⁰¹²³⁴⁵⁶⁷⁸⁹"

export function superscript(value: number): string {
  return [...String(value)].map((digit) => raised[Number(digit)] ?? digit).join("")
}

const segmentWidth = (content: string) => widthOf(content) + 2

function drawButton(frame: Frame, x: number, y: number, button: Button, look: Inks): number {
  const at = button.hotkey ? button.label.indexOf(button.hotkey) : -1
  let cursor = text(frame, x, y, "┤", look.border)
  const start = cursor
  if (at < 0) cursor = text(frame, cursor, y, button.label, look.muted)
  else {
    cursor = text(frame, cursor, y, button.label.slice(0, at), look.muted)
    cursor = text(frame, cursor, y, button.label.charAt(at), look.hotkey)
    cursor = text(frame, cursor, y, button.label.slice(at + 1), look.muted)
  }
  if (button.onPress) onClick({ x: start, y, columns: cursor - start, rows: 1 }, button.onPress)
  return text(frame, cursor, y, "├", look.border)
}

export function drawBoxFrame(frame: Frame, rect: Rect, title: BoxTitle, look: Inks): Rect {
  paint(frame, rect, look.plain)
  const inner = drawBox(frame.cells, rect, { border: "rounded", style: look.border })
  const y = rect.y
  const limit = rect.x + rect.columns - 2
  const number = title.number === undefined ? "" : superscript(title.number)
  const name = `${number}${title.name}`
  const rightWidth = title.right ? segmentWidth(title.right) + 1 : 0
  let x = rect.x + 2
  if (x + segmentWidth(name) <= limit) {
    x = text(frame, x, y, "┤", look.border)
    x = text(frame, x, y, number, look.hotkey)
    x = text(frame, x, y, title.name, look.bold)
    x = text(frame, x, y, "├", look.border) + 1
  }
  for (const button of title.buttons ?? []) {
    if (x + segmentWidth(button.label) > limit - rightWidth) break
    x = drawButton(frame, x, y, button, look) + 1
  }
  if (title.right && x + rightWidth <= limit + 1) {
    const rightX = rect.x + rect.columns - 2 - segmentWidth(title.right)
    text(frame, rightX, y, `┤`, look.border)
    text(frame, rightX + 1, y, title.right, look.muted)
    text(frame, rightX + 1 + widthOf(title.right), y, "├", look.border)
  }
  return { x: inner.x + 1, y: inner.y, columns: Math.max(0, inner.columns - 2), rows: inner.rows }
}
