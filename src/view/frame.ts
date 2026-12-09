import { drawBox, type Frame, paint, type Rect, text, widthOf } from "tui"
import { openMenu, type State } from "../state.ts"
import { onClick } from "./clicks.ts"
import type { Inks } from "./palette.ts"

/** A one-character hotkey colours its first match in the label; a longer one colours every character it lists. */
export type Button = { label: string; hotkey?: string; onPress?: () => void }
export type BoxTitle = { number?: number; name: string; buttons?: Button[]; right?: string; border?: number }

const raised = "⁰¹²³⁴⁵⁶⁷⁸⁹"

export function superscript(value: number): string {
  return [...String(value)].map((digit) => raised[Number(digit)] ?? digit).join("")
}

const segmentWidth = (content: string) => widthOf(content) + 2

function isHotkey(button: Button, char: string, index: number): boolean {
  const { hotkey, label } = button
  if (!hotkey) return false
  return hotkey.length === 1 ? index === label.indexOf(hotkey) : hotkey.includes(char)
}

function drawButton(frame: Frame, x: number, y: number, button: Button, look: Inks, border: number): number {
  let cursor = text(frame, x, y, "┤", border)
  const start = cursor
  ;[...button.label].forEach((char, index) => {
    cursor = text(frame, cursor, y, char, isHotkey(button, char, index) ? look.hotkey : look.muted)
  })
  if (button.onPress) onClick({ x: start, y, columns: cursor - start, rows: 1 }, button.onPress)
  return text(frame, cursor, y, "├", border)
}

export type BoxInner = Rect & { titleEnd: number }

export function drawBoxFrame(frame: Frame, rect: Rect, title: BoxTitle, look: Inks): BoxInner {
  paint(frame, rect, look.plain)
  const border = title.border ?? look.border
  drawBox(frame.cells, rect, { border: "rounded", style: border })
  const y = rect.y
  const limit = rect.x + rect.columns - 2
  const number = title.number === undefined ? "" : superscript(title.number)
  const name = `${number}${title.name}`
  const rightWidth = title.right ? segmentWidth(title.right) + 1 : 0
  let x = rect.x + 2
  if (x + segmentWidth(name) <= limit) {
    x = text(frame, x, y, "┤", border)
    x = text(frame, x, y, number, look.hotkey)
    x = text(frame, x, y, title.name, look.bold)
    x = text(frame, x, y, "├", border) + 1
  }
  for (const button of title.buttons ?? []) {
    if (x + segmentWidth(button.label) > limit - rightWidth) break
    x = drawButton(frame, x, y, button, look, border) + 1
  }
  if (title.right && x + rightWidth <= limit + 1) {
    const rightX = rect.x + rect.columns - 2 - segmentWidth(title.right)
    text(frame, rightX, y, `┤`, border)
    text(frame, rightX + 1, y, title.right, look.muted)
    text(frame, rightX + 1 + widthOf(title.right), y, "├", border)
  }
  return { ...boxInner(rect), titleEnd: x }
}

/** The rect drawBoxFrame draws into: inside the border, with a column of padding on each side. */
export function boxInner(rect: Rect): Rect {
  return { x: rect.x + 2, y: rect.y + 1, columns: Math.max(0, rect.columns - 4), rows: Math.max(0, rect.rows - 2) }
}

export function menuButton(state: State): Button {
  return { label: "menu", hotkey: "m", onPress: () => openMenu(state) }
}
