import { drawSparkline, type Frame, type Rect, text, truncate, widthOf } from "tui"
import type { Pressure, SystemSample } from "../collectors/system.ts"
import { compactBytes, uptimeText } from "../core/format.ts"
import type { State } from "../state.ts"
import { pointerIn, showTip, type Tip } from "./hover.ts"
import { AMBER, BLUE, colorInk, GREEN, type Inks, MUTED, PURPLE, RED, TEAL } from "./palette.ts"
import { volumeName } from "./system.ts"
import { drawPanel, thinBar, toneInk } from "./widgets.ts"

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
  tip: () => Tip
}

const pressureColors: Record<Pressure, number> = { normal: GREEN, warn: AMBER, critical: RED }
const gib = (bytes: number) => `${(bytes / 1024 ** 3).toFixed(1)}G`
const percent = (value: number) => `${Math.round(value)}%`
const average = (values: readonly number[]) => (values.length > 0 ? values.reduce((sum, value) => sum + value, 0) / values.length : 0)
const peak = (values: readonly number[]) => Math.max(0, ...values)
const historySpan = "4 min"

function cpuRow(state: State, sample: SystemSample): Row {
  const busiest = Math.max(0, ...sample.cpuCores)
  return {
    label: "CPU",
    share: sample.cpuTotal / 100,
    value: percent(sample.cpuTotal),
    note: { text: `${sample.cpuCores.length} cores`, color: MUTED },
    inline: "",
    history: state.cpuHistory,
    ceiling: 100,
    color: BLUE,
    fill: null,
    tip: () => ({
      title: `CPU ${percent(sample.cpuTotal)}`,
      lines: [
        { label: "cores", value: String(sample.cpuCores.length) },
        { label: "busiest core", value: percent(busiest) },
        { label: `average ${historySpan}`, value: percent(average(state.cpuHistory)) },
        { label: `peak ${historySpan}`, value: percent(peak(state.cpuHistory)) },
      ],
    }),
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
    tip: () => ({
      title: `GPU ${percent(gpu)}`,
      lines: [
        { label: `average ${historySpan}`, value: percent(average(state.gpuHistory)) },
        { label: `peak ${historySpan}`, value: percent(peak(state.gpuHistory)) },
      ],
    }),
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
    tip: () => ({
      title: `Memory ${gib(memory.used)} of ${gib(memory.total)}`,
      lines: [
        { label: "app", value: gib(memory.app), color: BLUE },
        { label: "wired", value: gib(memory.wired), color: AMBER },
        { label: "compressed", value: gib(memory.compressed), color: PURPLE },
        { label: "cached files", value: gib(memory.cached), color: TEAL },
        { label: "free", value: gib(memory.free) },
        { label: "swap used", value: `${gib(memory.swapUsed)} of ${gib(memory.swapTotal)}` },
        { label: "pressure", value: pressure ?? "unknown" },
      ],
    }),
  }
}

function networkRow(state: State, sample: SystemSample): Row {
  const incoming = state.netHistory.map((point) => point.in)
  const outgoing = state.netHistory.map((point) => point.out)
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
    tip: () => ({
      title: "Network",
      lines: [
        { label: "download", value: `${compactBytes(sample.netIn)}/s`, color: BLUE },
        { label: "upload", value: `${compactBytes(sample.netOut)}/s`, color: TEAL },
        { label: `peak down ${historySpan}`, value: `${compactBytes(peak(incoming))}/s` },
        { label: `peak up ${historySpan}`, value: `${compactBytes(peak(outgoing))}/s` },
      ],
    }),
  }
}

function diskRow(sample: SystemSample): Row {
  const disk = sample.disk
  const used = disk.size > 0 ? (disk.used / disk.size) * 100 : 0
  return {
    label: "DISK",
    share: used / 100,
    value: percent(used),
    note: { text: `${compactBytes(disk.size - disk.used)} free`, color: MUTED },
    inline: "",
    history: [],
    ceiling: 100,
    color: BLUE,
    fill: null,
    tip: () => ({
      title: "Disks",
      lines: sample.volumes.map((volume) => ({
        label: volumeName(volume.mount),
        value: `${compactBytes(volume.used)} of ${compactBytes(volume.size)}`,
      })),
    }),
  }
}

function allRows(state: State, sample: SystemSample): Row[] {
  const gpu = sample.gpu === null ? [] : [gpuRow(state, sample.gpu)]
  return [cpuRow(state, sample), ...gpu, memoryRow(state, sample), networkRow(state, sample), diskRow(sample)]
}

const keptFirst = ["CPU", "MEM", "NET", "GPU", "DISK"]

function rowsThatFit(rows: Row[], count: number): Row[] {
  const kept = new Set(keptFirst.filter((label) => rows.some((row) => row.label === label)).slice(0, count))
  return rows.filter((row) => kept.has(row.label))
}

export const machinePanelRows = { least: 3, most: 5 }

export function machineHeight(state: State, available: number): number {
  if (!state.system) return 0
  const rows = Math.min(allRows(state, state.system).length, available - 2)
  return rows >= machinePanelRows.least ? rows + 2 : 0
}

const labelWidth = 5
const valueWidth = 9
const noteWidth = 11

function sparkWidth(columns: number): number {
  if (columns >= 70) return Math.min(32, Math.floor(columns * 0.3))
  return columns >= 48 ? 12 : 0
}

function drawRow(frame: Frame, line: Rect, row: Row, look: Inks): void {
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
    drawSparkline(frame, { x: end - spark, y: line.y, columns: spark, rows: 1 }, row.history.slice(-spark), {
      min: 0,
      max: row.ceiling,
      style: colorInk(frame, row.color),
    })
  }
  if (pointerIn(frame, line)) showTip(row.tip())
}

function titleRight(sample: SystemSample): string {
  const parts: string[] = []
  if (sample.battery) parts.push(`${sample.battery.charging ? "charging" : "battery"} ${sample.battery.percent}%`)
  parts.push(`up ${uptimeText(sample.uptime)}`)
  return parts.join(" · ")
}

export function drawMachine(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const sample = state.system
  if (!sample) return
  const inner = drawPanel(frame, rect, "This Mac", look, titleRight(sample))
  rowsThatFit(allRows(state, sample), inner.rows).forEach((row, index) => {
    drawRow(frame, { ...inner, y: inner.y + index, rows: 1 }, row, look)
  })
}
