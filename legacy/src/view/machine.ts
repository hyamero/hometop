import { type Frame, type Rect, text, truncate, widthOf } from "tui"
import type { Pressure, SystemSample } from "../collectors/system.ts"
import { compactBytes, uptimeText } from "../core/format.ts"
import type { State } from "../state.ts"
import { AMBER, colorInk, type Inks, RED } from "./palette.ts"
import { dotMeter, tempColor } from "./widgets.ts"

type Row = {
  label: string
  share: number | null
  value: string
  valueColor: number | null
  inline: string
  aside: string
  degrees: number | null
}

const pressureColors: Record<Pressure, number | null> = { normal: null, warn: AMBER, critical: RED }
const percent = (value: number) => `${Math.round(value)}%`
export const degrees = (value: number) => `${Math.round(value)}°C`
const blankRow = { valueColor: null, inline: "", aside: "", degrees: null }

function cpuRow(state: State, sample: SystemSample): Row {
  return { ...blankRow, label: "CPU", share: sample.cpuTotal / 100, value: percent(sample.cpuTotal), degrees: state.temps?.cpu?.mean ?? null }
}

function gpuRow(gpu: number): Row {
  return { ...blankRow, label: "GPU", share: gpu / 100, value: percent(gpu) }
}

function memoryRow(sample: SystemSample): Row {
  const { memory, pressure } = sample
  return {
    ...blankRow,
    label: "MEM",
    share: memory.total > 0 ? memory.used / memory.total : 0,
    value: `${(memory.used / 1024 ** 3).toFixed(1)}/${Math.round(memory.total / 1024 ** 3)}G`,
    valueColor: pressure ? pressureColors[pressure] : null,
  }
}

function networkRow(sample: SystemSample): Row {
  return {
    ...blankRow,
    label: "NET",
    share: null,
    value: "",
    inline: `↓ ${compactBytes(sample.netIn)}/s   ↑ ${compactBytes(sample.netOut)}/s`,
  }
}

function diskRow(state: State, sample: SystemSample): Row {
  const disk = sample.disk
  const used = disk.size > 0 ? (disk.used / disk.size) * 100 : 0
  return { ...blankRow, label: "DISK", share: used / 100, value: percent(used), aside: `${compactBytes(disk.size - disk.used)} free`, degrees: state.temps?.ssd ?? null }
}

function allRows(state: State, sample: SystemSample): Row[] {
  const gpu = sample.gpu === null ? [] : [gpuRow(sample.gpu)]
  return [cpuRow(state, sample), ...gpu, memoryRow(sample), networkRow(sample), diskRow(state, sample)]
}

const keptFirst = ["CPU", "MEM", "NET", "GPU", "DISK"]

function rowsThatFit(rows: Row[], count: number): Row[] {
  const kept = new Set(keptFirst.filter((label) => rows.some((row) => row.label === label)).slice(0, count))
  return rows.filter((row) => kept.has(row.label))
}

export const machineRowsShown = { least: 3, most: 5 }

export function machineRowCount(state: State): number {
  return state.system ? allRows(state, state.system).length : 1
}

const labelWidth = 5
const degreesWidth = 5
const gap = 2

type Columns = { meter: number; value: number; aside: number; degrees: number }

function columnsFor(rows: Row[], columns: number): Columns {
  const value = Math.max(0, ...rows.map((row) => widthOf(row.value)))
  const aside = Math.max(0, ...rows.map((row) => widthOf(row.aside)))
  const degrees = rows.some((row) => row.degrees !== null) ? degreesWidth : 0
  const meter = Math.max(4, columns - labelWidth - 1 - value - (aside > 0 ? gap + aside : 0) - (degrees > 0 ? gap + degrees : 0))
  return { meter, value, aside, degrees }
}

function drawRow(frame: Frame, line: Rect, row: Row, layout: Columns, look: Inks): void {
  text(frame, line.x, line.y, row.label, look.muted)
  const meterX = line.x + labelWidth
  if (row.share !== null) dotMeter(frame, { x: meterX, y: line.y, columns: layout.meter, rows: 1 }, row.share, look)
  else text(frame, meterX, line.y, truncate(row.inline, layout.meter + 1 + layout.value), look.plain)
  const valueEnd = meterX + layout.meter + 1 + layout.value
  text(frame, valueEnd - widthOf(row.value), line.y, row.value, row.valueColor === null ? look.plain : colorInk(frame, row.valueColor))
  if (layout.aside > 0) text(frame, valueEnd + gap, line.y, row.aside, look.faint)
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
  const top = rect.y + Math.max(0, Math.floor((rect.rows - rows.length) / 2))
  const layout = columnsFor(rows, rect.columns)
  rows.forEach((row, index) => {
    drawRow(frame, { ...rect, y: top + index, rows: 1 }, row, layout, look)
  })
}
