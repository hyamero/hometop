import { type Frame, type Rect, text, truncate, widthOf } from "tui"
import type { Pressure, SystemSample } from "../collectors/system.ts"
import { compactBytes, uptimeText } from "../core/format.ts"
import type { State } from "../state.ts"
import { drawBraille } from "./braille.ts"
import { AMBER, BLUE, colorInk, GREEN, type Inks, MUTED, PURPLE, RED, TEAL } from "./palette.ts"
import { thinBar, toneInk } from "./widgets.ts"

type Note = { text: string; color: number }
type Row = {
  label: string
  share: number | null
  value: string
  note: Note | null
  inline: string
  history: readonly number[]
  ceiling: number
  color: number
  fill: number | null
}

const pressureColors: Record<Pressure, number> = { normal: GREEN, warn: AMBER, critical: RED }
const percent = (value: number) => `${Math.round(value)}%`
export const degrees = (value: number) => `${Math.round(value)}°C`
const withDegrees = (note: string, value: number | null | undefined) => (value == null ? note : `${note}  ${degrees(value)}`)
const peak = (values: readonly number[]) => Math.max(0, ...values)
const percentCeiling = 100

function cpuRow(state: State, sample: SystemSample): Row {
  return {
    label: "CPU",
    share: sample.cpuTotal / 100,
    value: percent(sample.cpuTotal),
    note: { text: withDegrees(`${sample.cpuCores.length} cores`, state.temps?.cpu?.mean), color: MUTED },
    inline: "",
    history: state.cpuHistory,
    ceiling: 100,
    color: BLUE,
    fill: null,
  }
}

function gpuRow(state: State, gpu: number): Row {
  return {
    label: "GPU",
    share: gpu / 100,
    value: percent(gpu),
    note: null,
    inline: "",
    history: state.gpuHistory,
    ceiling: 100,
    color: PURPLE,
    fill: null,
  }
}

function memoryRow(state: State, sample: SystemSample): Row {
  const memory = sample.memory
  const pressure = sample.pressure
  return {
    label: "MEM",
    share: memory.total > 0 ? memory.used / memory.total : 0,
    value: `${(memory.used / 1024 ** 3).toFixed(1)}/${Math.round(memory.total / 1024 ** 3)}G`,
    note: pressure ? { text: `● ${pressure}`, color: pressureColors[pressure] } : null,
    inline: "",
    history: state.memHistory,
    ceiling: 100,
    color: TEAL,
    fill: pressure ? pressureColors[pressure] : null,
  }
}

function networkRow(state: State, sample: SystemSample): Row {
  const incoming = state.netHistory.map((point) => point.in)
  return {
    label: "NET",
    share: null,
    value: "",
    note: null,
    inline: `↓ ${compactBytes(sample.netIn)}/s   ↑ ${compactBytes(sample.netOut)}/s`,
    history: incoming,
    ceiling: Math.max(1, peak(incoming)),
    color: BLUE,
    fill: null,
  }
}

function diskRow(state: State, sample: SystemSample): Row {
  const disk = sample.disk
  const used = disk.size > 0 ? (disk.used / disk.size) * 100 : 0
  return {
    label: "DISK",
    share: used / 100,
    value: percent(used),
    note: { text: withDegrees(`${compactBytes(disk.size - disk.used)} free`, state.temps?.ssd), color: MUTED },
    inline: "",
    history: [],
    ceiling: 100,
    color: BLUE,
    fill: null,
  }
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
const noteWidths = { least: 11, most: 17 }

function noteWidthFor(rows: Row[]): number {
  const widest = Math.max(0, ...rows.map((row) => (row.note ? widthOf(row.note.text) + 1 : 0)))
  return Math.min(noteWidths.most, Math.max(noteWidths.least, widest))
}

function sparkWidth(columns: number): number {
  if (columns >= 70) return Math.min(32, Math.floor(columns * 0.3))
  return columns >= 48 ? 12 : 0
}

function drawRow(frame: Frame, line: Rect, row: Row, noteWidth: number, look: Inks): void {
  const spark = sparkWidth(line.columns)
  const sparkGap = spark > 0 ? 2 : 0
  const barWidth = Math.max(4, line.columns - labelWidth - valueWidth - noteWidth - spark - sparkGap - 1)
  const end = line.x + line.columns
  text(frame, line.x, line.y, row.label, look.muted)
  const barX = line.x + labelWidth
  if (row.share !== null) {
    const fill = row.fill === null ? toneInk(frame, row.share * 100) : colorInk(frame, row.fill)
    thinBar(frame, { x: barX, y: line.y, columns: barWidth, rows: 1 }, row.share, fill, look.track)
  } else {
    text(frame, barX, line.y, truncate(row.inline, barWidth + valueWidth), look.plain)
  }
  const valueEnd = barX + barWidth + 1 + valueWidth
  text(frame, valueEnd - widthOf(row.value), line.y, row.value, look.plain)
  if (row.note) text(frame, valueEnd + 2, line.y, truncate(row.note.text, noteWidth - 1), colorInk(frame, row.note.color))
  if (spark > 0 && row.history.length > 0) {
    const color = row.ceiling === percentCeiling ? undefined : row.color
    drawBraille(frame, { x: end - spark, y: line.y, columns: spark, rows: line.rows }, row.history, { ceiling: row.ceiling, ...(color === undefined ? {} : { color }) })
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
  const noteWidth = noteWidthFor(rows)
  rows.forEach((row, index) => {
    drawRow(frame, { ...rect, y: rect.y + index * height, rows: height }, row, noteWidth, look)
  })
}
