import { type Frame, type Rect, text, truncate, widthOf } from "tui"
import type { Pressure, SystemSample } from "../collectors/system.ts"
import { compactBytes, uptimeText } from "../core/format.ts"
import type { State } from "../state.ts"
import { drawBraille } from "./braille.ts"
import { AMBER, BLUE, colorInk, GREEN, type Inks, MUTED, PURPLE, RED, TEAL } from "./palette.ts"
import { dotMeter, tempColor } from "./widgets.ts"

type Note = { text: string; color: number; degrees?: number | null | undefined }
type Row = {
  label: string
  share: number | null
  value: string
  note: Note | null
  inline: string
  history: readonly number[]
  ceiling: number
  color: number
}

const pressureColors: Record<Pressure, number> = { normal: GREEN, warn: AMBER, critical: RED }
const percent = (value: number) => `${Math.round(value)}%`
export const degrees = (value: number) => `${Math.round(value)}°C`
const degreesText = (note: Note) => (note.degrees == null ? "" : `  ${degrees(note.degrees)}`)
const peak = (values: readonly number[]) => Math.max(0, ...values)
const percentCeiling = 100

function cpuRow(state: State, sample: SystemSample): Row {
  return {
    label: "CPU",
    share: sample.cpuTotal / 100,
    value: percent(sample.cpuTotal),
    note: { text: `${sample.cpuCores.length} cores`, color: MUTED, degrees: state.temps?.cpu?.mean },
    inline: "",
    history: state.cpuHistory,
    ceiling: 100,
    color: BLUE,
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
  }
}

function diskRow(state: State, sample: SystemSample): Row {
  const disk = sample.disk
  const used = disk.size > 0 ? (disk.used / disk.size) * 100 : 0
  return {
    label: "DISK",
    share: used / 100,
    value: percent(used),
    note: { text: `${compactBytes(disk.size - disk.used)} free`, color: MUTED, degrees: state.temps?.ssd },
    inline: "",
    history: [],
    ceiling: 100,
    color: BLUE,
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
  const widest = Math.max(0, ...rows.map((row) => (row.note ? widthOf(row.note.text + degreesText(row.note)) + 1 : 0)))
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
    dotMeter(frame, { x: barX, y: line.y, columns: barWidth, rows: 1 }, row.share, look)
  } else {
    text(frame, barX, line.y, truncate(row.inline, barWidth + valueWidth), look.plain)
  }
  const valueEnd = barX + barWidth + 1 + valueWidth
  text(frame, valueEnd - widthOf(row.value), line.y, row.value, look.plain)
  if (row.note) {
    const noteEnd = text(frame, valueEnd + 2, line.y, truncate(row.note.text, noteWidth - 1), colorInk(frame, row.note.color))
    const room = valueEnd + 1 + noteWidth - noteEnd
    if (row.note.degrees != null && widthOf(degreesText(row.note)) <= room) text(frame, noteEnd, line.y, degreesText(row.note), colorInk(frame, tempColor(row.note.degrees)))
  }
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
