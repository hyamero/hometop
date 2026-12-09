import { type Frame, type Rect, text, truncate, widthOf } from "tui"
import type { Pressure, SystemSample } from "../collectors/system.ts"
import { compactBytes, uptimeText } from "../core/format.ts"
import type { State } from "../state.ts"
import { drawBraille } from "./braille.ts"
import { AMBER, BLUE, colorInk, type Inks, PURPLE, RED, TEAL } from "./palette.ts"
import { dotMeter, tempColor } from "./widgets.ts"

type Row = {
  label: string
  share: number | null
  value: string
  valueColor: number | null
  inline: string
  history: readonly number[]
  ceiling: number
  color: number
  /** Shown where the history would be, for a row that has none. */
  aside: string
  degrees: number | null
}

const pressureColors: Record<Pressure, number | null> = { normal: null, warn: AMBER, critical: RED }
const percent = (value: number) => `${Math.round(value)}%`
export const degrees = (value: number) => `${Math.round(value)}°C`
const peak = (values: readonly number[]) => Math.max(0, ...values)
const percentCeiling = 100
const blankRow = { valueColor: null, inline: "", history: [], ceiling: percentCeiling, color: BLUE, aside: "", degrees: null }

function cpuRow(state: State, sample: SystemSample): Row {
  return { ...blankRow, label: "CPU", share: sample.cpuTotal / 100, value: percent(sample.cpuTotal), history: state.cpuHistory, degrees: state.temps?.cpu?.mean ?? null }
}

function gpuRow(state: State, gpu: number): Row {
  return { ...blankRow, label: "GPU", share: gpu / 100, value: percent(gpu), history: state.gpuHistory, color: PURPLE }
}

function memoryRow(state: State, sample: SystemSample): Row {
  const { memory, pressure } = sample
  return {
    ...blankRow,
    label: "MEM",
    share: memory.total > 0 ? memory.used / memory.total : 0,
    value: `${(memory.used / 1024 ** 3).toFixed(1)}/${Math.round(memory.total / 1024 ** 3)}G`,
    valueColor: pressure ? pressureColors[pressure] : null,
    history: state.memHistory,
    color: TEAL,
  }
}

function networkRow(state: State, sample: SystemSample): Row {
  const incoming = state.netHistory.map((point) => point.in)
  return {
    ...blankRow,
    label: "NET",
    share: null,
    value: "",
    inline: `↓ ${compactBytes(sample.netIn)}/s   ↑ ${compactBytes(sample.netOut)}/s`,
    history: incoming,
    ceiling: Math.max(1, peak(incoming)),
  }
}

function diskRow(state: State, sample: SystemSample): Row {
  const disk = sample.disk
  const used = disk.size > 0 ? (disk.used / disk.size) * 100 : 0
  return { ...blankRow, label: "DISK", share: used / 100, value: percent(used), aside: `${compactBytes(disk.size - disk.used)} free`, degrees: state.temps?.ssd ?? null }
}

function allRows(state: State, sample: SystemSample): Row[] {
  const gpu = sample.gpu === null ? [] : [gpuRow(state, sample.gpu)]
  return [cpuRow(state, sample), ...gpu, memoryRow(state, sample), networkRow(state, sample), diskRow(state, sample)]
}

const keptFirst = ["CPU", "MEM", "NET", "GPU", "DISK"]

function rowsThatFit(rows: Row[], count: number): Row[] {
  const kept = new Set(keptFirst.filter((label) => rows.some((row) => row.label === label)).slice(0, count))
  return rows.filter((row) => kept.has(row.label))
}

export const machineRowsShown = { least: 3, most: 5 }
export const maxRowHeight = 2

export function machineRowCount(state: State): number {
  return state.system ? allRows(state, state.system).length : 1
}

const labelWidth = 5
const valueWidth = 9
const degreesWidth = 5
const gap = 2

function historyWidth(columns: number): number {
  if (columns >= 70) return Math.min(24, Math.floor(columns * 0.25))
  return columns >= 48 ? 10 : 0
}

type Columns = { meter: number; history: number; degrees: number }

function columnsFor(rows: Row[], columns: number): Columns {
  const history = historyWidth(columns)
  const degrees = rows.some((row) => row.degrees !== null) ? degreesWidth : 0
  const meter = Math.max(4, columns - labelWidth - 1 - valueWidth - (history > 0 ? gap + history : 0) - (degrees > 0 ? gap + degrees : 0))
  return { meter, history, degrees }
}

function drawHistory(frame: Frame, rect: Rect, row: Row, look: Inks): void {
  if (row.history.length === 0) {
    text(frame, rect.x, rect.y, truncate(row.aside, rect.columns), look.faint)
    return
  }
  text(frame, rect.x, rect.y, "⣀".repeat(rect.columns), look.track)
  const color = row.ceiling === percentCeiling ? undefined : row.color
  drawBraille(frame, rect, row.history, { ceiling: row.ceiling, ...(color === undefined ? {} : { color }) })
}

function drawRow(frame: Frame, line: Rect, row: Row, layout: Columns, look: Inks): void {
  text(frame, line.x, line.y, row.label, look.muted)
  const meterX = line.x + labelWidth
  if (row.share !== null) dotMeter(frame, { x: meterX, y: line.y, columns: layout.meter, rows: 1 }, row.share, look)
  else text(frame, meterX, line.y, truncate(row.inline, layout.meter + 1 + valueWidth), look.plain)
  const valueEnd = meterX + layout.meter + 1 + valueWidth
  text(frame, valueEnd - widthOf(row.value), line.y, row.value, row.valueColor === null ? look.plain : colorInk(frame, row.valueColor))
  const historyX = valueEnd + gap
  if (layout.history > 0) drawHistory(frame, { x: historyX, y: line.y, columns: layout.history, rows: 1 }, row, look)
  if (layout.degrees > 0 && row.degrees !== null) {
    const reading = degrees(row.degrees)
    text(frame, line.x + line.columns - widthOf(reading), line.y, reading, colorInk(frame, tempColor(row.degrees)))
  }
}

export function machineTitle(sample: SystemSample | null): string | undefined {
  if (!sample) return undefined
  const parts: string[] = []
  if (sample.battery) parts.push(`BAT${sample.battery.charging ? "▴" : "▾"} ${sample.battery.percent}%`)
  parts.push(`up ${uptimeText(sample.uptime)}`)
  return parts.join(" · ")
}

export function drawMachineRows(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const sample = state.system
  if (!sample) {
    text(frame, rect.x, rect.y, "collecting system stats…", look.faint, rect)
    return
  }
  const rows = rowsThatFit(allRows(state, sample), rect.rows)
  const height = Math.max(1, Math.min(maxRowHeight, Math.floor(rect.rows / Math.max(1, rows.length))))
  const layout = columnsFor(rows, rect.columns)
  rows.forEach((row, index) => {
    drawRow(frame, { ...rect, y: rect.y + index * height, rows: 1 }, row, layout, look)
  })
}
