import { center, type Frame, type Rect, text, truncate, widthOf, wrap } from "tui"
import { mainItems, optionRows } from "../menu.ts"
import type { State } from "../state.ts"
import { drawLogo, logoSize } from "./banner.ts"
import { onClick } from "./clicks.ts"
import { dimScreen } from "./dim.ts"
import { drawBoxFrame } from "./frame.ts"
import { type Inks, PANEL } from "./palette.ts"

const logoWord = "hometop"
const backdropDim = 0.6

export const menuTop = (screenRows: number, boxRows: number) => Math.max(1, Math.floor((screenRows - boxRows) / 3))

const helpRows: [string, string][] = [
  ["tab  shift+tab", "Switch tab"],
  ["o  s  a", "Open Overview, System or AI"],
  ["1 … 6", "Hide or show a box"],
  ["⋯", "A box with no room right now"],
  ["m  esc", "Open or close this menu"],
  ["?  h", "Show this help"],
  ["c  f  d", "Next wallpaper place, fish, mood"],
  ["↑  ↓", "Select a process"],
  ["r", "Reverse the process order"],
  ["←  →", "Change the process sort"],
  ["q  ctrl+c", "Quit"],
  ["mouse", "Click tabs, buttons and hint entries;"],
  ["", "hover charts and contribution days"],
]

const footers = {
  main: "↑↓ select   enter open   esc close",
  options: "↑↓ select   enter toggle   ←→ change   esc back",
  help: "esc back",
}

function swallowClicks(frame: Frame): void {
  onClick(frame.rect, () => {})
}

function overlay(frame: Frame, columns: number, rows: number, name: string, footer: string, look: Inks): Rect {
  const centred = center(frame.rect, Math.min(columns, frame.rect.columns - 2), Math.min(rows, frame.rect.rows - 2))
  const box = { ...centred, y: menuTop(frame.rect.rows, centred.rows) }
  const inner = drawBoxFrame(frame, box, { name, border: look.menuBorder }, look)
  const footerY = box.y + box.rows - 1
  const footerText = ` ${footer} `
  if (widthOf(footerText) + 4 <= box.columns) text(frame, box.x + box.columns - 2 - widthOf(footerText), footerY, footerText, look.faint)
  return inner
}

function centered(frame: Frame, rect: Rect, y: number, value: string, style: number): number {
  const x = rect.x + Math.max(0, Math.floor((rect.columns - widthOf(value)) / 2))
  text(frame, x, y, value, style, rect)
  return x
}

function drawMain(frame: Frame, state: State, look: Inks): void {
  const logo = logoSize(logoWord, 44)
  const inner = overlay(frame, 50, logo.rows + mainItems.length * 2 + 4, "menu", footers.main, look)
  drawLogo(frame, { ...inner, rows: logo.rows }, logoWord, state.now, PANEL)
  const selected = state.menu?.index ?? 0
  mainItems.forEach((item, index) => {
    const y = inner.y + logo.rows + 1 + index * 2
    if (y >= inner.y + inner.rows) return
    const active = index === selected
    const label = active ? `▸ ${item.label} ◂` : `  ${item.label}  `
    const x = centered(frame, inner, y, label, active ? look.selected : look.plain)
    text(frame, x + 2, y, item.label.charAt(0), active ? look.selectedHotkey : look.hotkey)
    onClick({ x, y, columns: widthOf(label), rows: 1 }, () => {
      if (item.page === "quit") state.quitting = true
      else state.menu = { page: item.page, index: 0 }
    })
  })
}

function drawOptions(frame: Frame, state: State, look: Inks): void {
  const rows = optionRows(state)
  const sections = new Set(rows.map((row) => row.section)).size
  const inner = overlay(frame, 76, rows.length + sections * 2 + 1, "options", footers.options, look)
  const listWidth = Math.min(34, Math.floor(inner.columns / 2))
  const selected = state.menu?.index ?? 0
  const headings: { line: number; section: string }[] = []
  const lines: number[] = []
  let line = -1
  rows.forEach((row, index) => {
    if (row.section !== rows[index - 1]?.section) {
      line += index === 0 ? 1 : 2
      headings.push({ line, section: row.section })
    }
    line++
    lines.push(line)
  })
  const scroll = Math.max(0, (lines[selected] ?? 0) - (inner.rows - 1))
  const rowAt = (at: number) => (at >= scroll && at - scroll < inner.rows ? inner.y + at - scroll : null)
  for (const heading of headings) {
    const y = rowAt(heading.line)
    if (y !== null) text(frame, inner.x, y, heading.section, look.muted, inner)
  }
  rows.forEach((row, index) => {
    const y = rowAt(lines[index] ?? 0)
    if (y === null) return
    const active = index === selected
    const value = row.value ? row.value.padStart(listWidth - widthOf(row.label) - 3) : ""
    const line = ` ${row.label} ${value}`
    text(frame, inner.x, y, truncate(line.padEnd(listWidth), listWidth), active ? look.selected : look.plain)
    onClick({ x: inner.x, y, columns: listWidth, rows: 1 }, () => {
      if (state.menu) state.menu.index = index
      row.press()
    })
  })
  const description = rows[selected]?.description ?? []
  const pane = { x: inner.x + listWidth + 3, y: inner.y, columns: inner.columns - listWidth - 3, rows: inner.rows }
  let paragraphY = pane.y
  description.forEach((paragraph, index) => {
    for (const wrapped of wrap(paragraph, pane.columns)) text(frame, pane.x, paragraphY++, wrapped, index === 0 ? look.bold : look.muted, pane)
    paragraphY++
  })
}

function drawHelp(frame: Frame, look: Inks): void {
  const inner = overlay(frame, 64, helpRows.length + 4, "help", footers.help, look)
  const keyWidth = Math.max(...helpRows.map(([key]) => widthOf(key))) + 2
  helpRows.forEach(([key, description], index) => {
    const y = inner.y + index
    if (y >= inner.y + inner.rows) return
    text(frame, inner.x + keyWidth - 2 - widthOf(key), y, key, look.hotkey, inner)
    text(frame, inner.x + keyWidth, y, description, look.plain, inner)
  })
}

export function drawMenu(frame: Frame, state: State, look: Inks): void {
  if (!state.menu) return
  swallowClicks(frame)
  dimScreen(frame, backdropDim)
  if (state.menu.page === "main") drawMain(frame, state, look)
  if (state.menu.page === "options") drawOptions(frame, state, look)
  if (state.menu.page === "help") drawHelp(frame, look)
}
