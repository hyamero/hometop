import { type Frame, type Rect, text, truncate, widthOf } from "tui"
import type { Proc } from "../collectors/system.ts"
import { compactBytes } from "../core/format.ts"
import { cycleSort, type ProcSort, type State } from "../state.ts"
import { brailleColumns, heatColor } from "./braille.ts"
import { drawBoxFrame } from "./frame.ts"
import { FAINT, HOTKEY, type Inks, ink, MUTED, PANEL, RAISED, TEXT, WHITE } from "./palette.ts"

export function sortedProcesses(processes: Proc[], sort: ProcSort, reverse = false): Proc[] {
  const sorted = [...processes].sort((a, b) => (sort === "cpu" ? b.cpu - a.cpu : b.rss - a.rss))
  return reverse ? sorted.reverse() : sorted
}

const pidWidth = 6
const programWidth = 22
const userWidth = 13
const memWidth = 6
const historyWidth = 10
const cpuWidth = 6
const quietCeiling = 25
const idleCpu = 0.5

type Columns = { program: number; command: number; user: number; history: number }

/** Every cell is followed by one space, as drawLine lays them out. */
function columnsFor(width: number): Columns {
  const history = width >= 64 ? historyWidth : 0
  const user = width >= 80 ? userWidth : 0
  const fixed = pidWidth + 1 + (user > 0 ? user + 1 : 0) + memWidth + 2 + (history > 0 ? history + 1 : 0) + cpuWidth + 1
  const rest = width - fixed - 1
  const command = width >= 90 ? rest - programWidth - 1 : 0
  return { program: command > 0 ? programWidth : rest, command, user, history }
}

type Cell = { text: string; width: number; color: number; right?: boolean; bold?: boolean }

function drawLine(frame: Frame, x: number, y: number, cells: Cell[], background: number): number {
  let cursor = x
  for (const cell of cells) {
    if (cell.width <= 0) continue
    const shown = truncate(cell.text, cell.width)
    const start = cell.right ? cursor + cell.width - widthOf(shown) : cursor
    text(frame, start, y, shown, ink(frame, cell.color, background, cell.bold ?? false))
    cursor += cell.width + (cell === cells.at(-1) ? 0 : 1)
  }
  return cursor
}

/** One row of braille dots for a process's recent CPU, two samples a cell, scaled to its own peak so its rhythm shows. */
function drawHistory(frame: Frame, x: number, y: number, values: readonly number[], background: number): void {
  const recent = values.slice(-historyWidth * 2)
  const ceiling = Math.max(quietCeiling, ...recent)
  const padded = [...Array<number>(historyWidth * 2 - recent.length).fill(0), ...recent]
  for (let cell = 0; cell < historyWidth; cell++) {
    const pair = padded.slice(cell * 2, cell * 2 + 2)
    const glyph = brailleColumns(pair, ceiling, 1)[0] ?? " "
    const color = glyph === " " ? 0x2e2e2e : heatColor(Math.min(1, Math.max(...pair) / 100))
    text(frame, x + cell, y, glyph === " " ? "⣀" : glyph, ink(frame, color, background))
  }
}

function header(state: State, layout: Columns): Cell[] {
  const mark = state.procReverse ? "▲" : "▼"
  const label = (name: string, sort: ProcSort | null) => (sort === state.procSort ? `${mark}${name}` : name)
  const color = (sort: ProcSort | null) => (sort === state.procSort ? HOTKEY : MUTED)
  return [
    { text: "PID", width: pidWidth, color: MUTED, right: true },
    { text: "PROGRAM", width: layout.program, color: MUTED },
    { text: "COMMAND", width: layout.command, color: MUTED },
    { text: "USER", width: layout.user, color: MUTED },
    { text: label("MEM", "mem"), width: memWidth + 1, color: color("mem"), right: true, bold: state.procSort === "mem" },
    { text: "", width: layout.history, color: MUTED },
    { text: label("CPU%", "cpu"), width: cpuWidth + 1, color: color("cpu"), right: true, bold: state.procSort === "cpu" },
  ]
}

function row(proc: Proc, layout: Columns, selected: boolean): Cell[] {
  const idle = proc.cpu < idleCpu
  return [
    { text: String(proc.pid), width: pidWidth, color: selected ? WHITE : MUTED, right: true },
    { text: proc.name, width: layout.program, color: selected ? WHITE : idle ? MUTED : TEXT, bold: selected },
    { text: proc.command, width: layout.command, color: FAINT },
    { text: proc.user, width: layout.user, color: idle ? FAINT : MUTED },
    { text: compactBytes(proc.rss), width: memWidth + 1, color: idle ? MUTED : TEXT, right: true },
    { text: "", width: layout.history, color: MUTED },
    { text: proc.cpu.toFixed(1), width: cpuWidth + 1, color: idle ? FAINT : heatColor(Math.min(1, proc.cpu / 100)), right: true },
  ]
}

function drawCounter(frame: Frame, rect: Rect, label: string, look: Inks): void {
  const y = rect.y + rect.rows - 1
  const x = rect.x + rect.columns - 3 - widthOf(label)
  text(frame, x, y, "┤", look.border)
  text(frame, x + 1, y, label, look.muted)
  text(frame, x + 1 + widthOf(label), y, "├", look.border)
}

export function drawProcesses(frame: Frame, rect: Rect, number: number, state: State, look: Inks): void {
  const buttons = [
    { label: `← ${state.procSort} →`, hotkey: "←→", onPress: () => cycleSort(state, 1) },
    {
      label: "reverse",
      hotkey: "r",
      onPress: () => {
        state.procReverse = !state.procReverse
      },
    },
  ]
  const inner = drawBoxFrame(frame, rect, { number, name: "proc", buttons, right: `${state.processes.length} running` }, look)
  const layout = columnsFor(inner.columns)
  drawLine(frame, inner.x, inner.y, header(state, layout), PANEL)
  if (state.processes.length === 0) {
    text(frame, inner.x, inner.y + 1, "loading…", look.faint, inner)
    return
  }
  const visible = Math.max(0, inner.rows - 1)
  const selected = Math.min(state.procSelected, state.processes.length - 1)
  state.procOffset = Math.min(selected, Math.max(state.procOffset, selected - visible + 1))
  const historyX = inner.x + pidWidth + 1 + layout.program + 1 + (layout.command > 0 ? layout.command + 1 : 0) + (layout.user > 0 ? layout.user + 1 : 0) + memWidth + 2
  sortedProcesses(state.processes, state.procSort, state.procReverse)
    .slice(state.procOffset, state.procOffset + visible)
    .forEach((proc, index) => {
      const y = inner.y + 1 + index
      const chosen = state.procOffset + index === selected
      const background = chosen ? RAISED : PANEL
      if (chosen) text(frame, inner.x - 1, y, " ".repeat(inner.columns + 2), ink(frame, TEXT, RAISED))
      drawLine(frame, inner.x, y, row(proc, layout, chosen), background)
      if (layout.history > 0) drawHistory(frame, historyX, y, state.procHistory.get(proc.pid) ?? [proc.cpu], background)
    })
  drawCounter(frame, rect, `${selected + 1}/${state.processes.length}`, look)
}
