import { type Frame, type Rect, split, text, truncate } from "tui"
import { dataVolume, type Proc, type SystemSample } from "../collectors/system.ts"
import { compactBytes } from "../core/format.ts"
import { cycleSort, type State } from "../state.ts"
import type { BoxSize, BoxView } from "./boxes.ts"
import { drawBraille } from "./braille.ts"
import { drawChart, drawLegend, plotChart } from "./chart.ts"
import { degrees } from "./machine.ts"
import { drawBoxFrame, menuButton } from "./frame.ts"
import { AMBER, BLUE, colorInk, type Inks, PURPLE, TEAL } from "./palette.ts"
import { thinBar, toneInk } from "./widgets.ts"

const share = (used: number, size: number) => (size > 0 ? (used / size) * 100 : 0)
const gib = (bytes: number) => `${(bytes / 1024 ** 3).toFixed(1)}G`

function percentMeter(frame: Frame, rect: Rect, label: string, used: number, look: Inks, suffix = "") {
  const suffixText = `${Math.round(used)}%`.padStart(4) + suffix
  const meterX = rect.x + label.length + 1
  const meterWidth = Math.max(0, rect.columns - label.length - suffixText.length - 2)
  text(frame, rect.x, rect.y, label, look.muted)
  const tone = toneInk(frame, used)
  thinBar(frame, { x: meterX, y: rect.y, columns: meterWidth, rows: 1 }, used / 100, tone, look.track)
  text(frame, meterX + meterWidth + 1, rect.y, suffixText, tone, rect)
}

const coreColumns = (columns: number) => (columns >= 60 ? 3 : 2)
const coresPanelWidth = 42
const chartBesideColumns = 80

function drawCores(frame: Frame, rect: Rect, sample: SystemSample, columns: number, look: Inks) {
  const slots = split({ ...rect, rows: 1 }, "columns", Array(columns).fill(-1), 2)
  const labelWidth = String(sample.cpuCores.length - 1).length
  sample.cpuCores.forEach((used, index) => {
    const slot = slots[index % columns]
    const row = Math.floor(index / columns)
    if (!slot || row >= rect.rows) return
    percentMeter(frame, { ...slot, y: rect.y + row }, String(index).padStart(labelWidth), used, look)
  })
}

function cpuSeries(state: State, sample: SystemSample) {
  return [
    { name: "CPU", legend: `CPU ${Math.round(sample.cpuTotal)}%`, color: BLUE, values: state.cpuHistory },
    ...(sample.gpu !== null && state.gpuHistory.length > 0 ? [{ name: "GPU", legend: `GPU ${Math.round(sample.gpu)}%`, color: PURPLE, values: state.gpuHistory }] : []),
  ]
}

function drawCpu(frame: Frame, rect: Rect, number: number, state: State, sample: SystemSample, look: Inks) {
  const series = cpuSeries(state, sample)
  const cpuTemps = state.temps?.cpu
  const tempButton = cpuTemps ? [{ label: `${degrees(cpuTemps.mean)} max ${degrees(cpuTemps.max)}` }] : []
  const inner = drawBoxFrame(frame, rect, { number, name: "cpu", buttons: [menuButton(state), ...tempButton] }, look)
  drawLegend(frame, rect, inner.titleEnd, series, look)
  if (inner.columns < chartBesideColumns) {
    drawCores(frame, inner, sample, coreColumns(inner.columns), look)
    return
  }
  const [chartRect, coresRect] = split(inner, "columns", [-1, coresPanelWidth], 3)
  if (coresRect) drawCores(frame, coresRect, sample, 2, look)
  if (!chartRect) return
  const points = Math.max(...series.map((entry) => entry.values.length))
  plotChart(frame, chartRect, { series, ceiling: 100, format: (value) => `${Math.round(value)}%`, ...historySpec(state, sample, points) }, look)
}

function cpuRows(state: State, columns: number): number {
  const cores = state.system?.cpuCores.length ?? 1
  const perRow = columns - 4 < chartBesideColumns ? coreColumns(columns - 4) : 2
  return 2 + Math.max(Math.ceil(cores / perRow), 4)
}

const memoryRows = 7
const minChartHeight = 6

const memoryParts = [
  { key: "app", label: "app", color: BLUE },
  { key: "wired", label: "wired", color: AMBER },
  { key: "compressed", label: "compressed", color: PURPLE },
  { key: "cached", label: "cached", color: TEAL },
] as const

function drawMemory(frame: Frame, rect: Rect, number: number, state: State, sample: SystemSample, look: Inks) {
  const memory = sample.memory
  const inner = drawBoxFrame(frame, rect, { number, name: "mem", right: `${gib(memory.used)}/${Math.round(memory.total / 1024 ** 3)}G` }, look)
  let x = inner.x
  for (const part of memoryParts) {
    const width = Math.round((memory[part.key] / Math.max(1, memory.total)) * inner.columns)
    text(frame, x, inner.y, "━".repeat(Math.max(0, Math.min(width, inner.x + inner.columns - x))), colorInk(frame, part.color))
    x += width
  }
  if (x < inner.x + inner.columns) text(frame, x, inner.y, "─".repeat(inner.x + inner.columns - x), look.track)
  const legend = [
    ...memoryParts.map((part) => ({ label: part.label, value: gib(memory[part.key]), color: colorInk(frame, part.color) })),
    { label: "free", value: gib(memory.free), color: look.faint },
    { label: "swap", value: `${gib(memory.swapUsed)}/${gib(memory.swapTotal)}`, color: look.faint },
  ]
  const legendColumns = inner.rows - 1 >= legend.length ? 1 : 2
  const slots = split({ ...inner, rows: 1 }, "columns", Array(legendColumns).fill(-1), 2)
  legend.forEach((entry, index) => {
    const slot = slots[index % legendColumns]
    const y = inner.y + 1 + Math.floor(index / legendColumns)
    if (!slot || y >= inner.y + inner.rows) return
    text(frame, slot.x, y, "● ", entry.color)
    text(frame, slot.x + 2, y, entry.label, look.muted)
    text(frame, slot.x + slot.columns - entry.value.length, y, entry.value, look.plain)
  })
  const legendRows = 1 + Math.ceil(legend.length / legendColumns)
  const stripRows = inner.rows - legendRows
  if (stripRows > 0) drawBraille(frame, { ...inner, y: inner.y + legendRows, rows: stripRows }, state.memHistory, { ceiling: 100 })
}

const clockTime = (ms: number) => new Date(ms).toTimeString().slice(0, 8)

function historyAxis(points: number, every: number): string[] {
  const minutes = Math.round((points * every) / 60_000)
  return minutes >= 2 ? [`-${minutes}m`, `-${Math.round(minutes / 2)}m`, "now"] : ["", "now"]
}

function historySpec(state: State, sample: SystemSample, points: number) {
  const every = state.config.intervalMs
  return {
    pointLabel: (index: number) => clockTime(sample.at - (points - 1 - index) * every),
    axis: historyAxis(points, every),
  }
}

function drawNetwork(frame: Frame, rect: Rect, number: number, state: State, sample: SystemSample, look: Inks) {
  const series = [
    { name: "download", legend: `↓ ${compactBytes(sample.netIn)}/s`, color: BLUE, values: state.netHistory.map((point) => point.in) },
    { name: "upload", legend: `↑ ${compactBytes(sample.netOut)}/s`, color: TEAL, values: state.netHistory.map((point) => point.out) },
  ]
  drawChart(frame, rect, { number, name: "net" }, { series, format: (value) => `${compactBytes(value)}/s`, ...historySpec(state, sample, state.netHistory.length) }, look)
}

export const volumeName = (mount: string) => (mount === dataVolume ? "/" : mount.replace(/^\/Volumes\//, ""))

function drawDisks(frame: Frame, rect: Rect, number: number, state: State, sample: SystemSample, look: Inks) {
  const ssd = state.temps?.ssd
  const inner = drawBoxFrame(frame, rect, { number, name: "disks", ...(ssd == null ? {} : { buttons: [{ label: `ssd ${degrees(ssd)}` }] }) }, look)
  const nameWidth = Math.min(14, Math.max(...sample.volumes.map((volume) => volumeName(volume.mount).length), 4))
  sample.volumes.forEach((volume, index) => {
    if (index >= inner.rows) return
    const size = ` ${compactBytes(volume.used)}/${compactBytes(volume.size)}`
    const row = { ...inner, y: inner.y + index, rows: 1 }
    percentMeter(frame, row, truncate(volumeName(volume.mount), nameWidth).padEnd(nameWidth), share(volume.used, volume.size), look, size)
  })
  const battery = sample.battery
  const row = inner.y + sample.volumes.length
  if (battery && row < inner.y + inner.rows) {
    const heat = state.temps?.battery == null ? "" : ` · ${degrees(state.temps.battery)}`
    text(frame, inner.x, row, `battery ${battery.percent}% ${battery.charging ? "charging" : "on battery"}${heat}`, look.muted, inner)
  }
}

export function sortedProcesses(processes: Proc[], sort: "cpu" | "mem"): Proc[] {
  return [...processes].sort((a, b) => (sort === "cpu" ? b.cpu - a.cpu : b.rss - a.rss))
}

function drawProcesses(frame: Frame, rect: Rect, number: number, state: State, look: Inks) {
  const buttons = [
    { label: "↑↓", hotkey: "↑↓" },
    { label: `← ${state.procSort} →`, hotkey: "←→", onPress: () => cycleSort(state, 1) },
  ]
  const inner = drawBoxFrame(frame, rect, { number, name: "proc", buttons, right: `${state.processes.length} running` }, look)
  const nameWidth = Math.max(8, inner.columns - 7 - 7 - 8)
  const row = (pid: string, name: string, cpu: string, mem: string) =>
    `${pid.padStart(6)} ${truncate(name, nameWidth).padEnd(nameWidth)}${cpu.padStart(7)}${mem.padStart(8)}`
  text(frame, inner.x, inner.y, row("PID", "NAME", "CPU%", "MEM"), look.faint, inner)
  const rows = sortedProcesses(state.processes, state.procSort).slice(state.procOffset, state.procOffset + inner.rows - 1)
  if (state.processes.length === 0) text(frame, inner.x, inner.y + 1, "loading…", look.faint, inner)
  rows.forEach((proc, index) => {
    const line = { ...inner, y: inner.y + 1 + index, rows: 1 }
    text(frame, line.x, line.y, row(String(proc.pid), proc.name, proc.cpu.toFixed(1), compactBytes(proc.rss)), look.plain, inner)
  })
}

function waiting(frame: Frame, rect: Rect, number: number, name: string, look: Inks) {
  const inner = drawBoxFrame(frame, rect, { number, name }, look)
  text(frame, inner.x, inner.y, "collecting system stats…", look.faint, inner)
}

export function systemBoxes(frame: Frame, state: State, look: Inks): Record<string, BoxView> {
  const sample = state.system
  const view = (id: string, size: (columns: number) => BoxSize, draw: (rect: Rect, number: number, sample: SystemSample) => void): BoxView => ({
    size,
    draw: (rect, number) => (sample ? draw(rect, number, sample) : waiting(frame, rect, number, id, look)),
  })
  const volumes = sample?.volumes.length ?? 1
  return {
    cpu: view("cpu", (columns) => ({ minRows: 5, minColumns: 40, rows: cpuRows(state, columns) }), (rect, number, s) => drawCpu(frame, rect, number, state, s, look)),
    mem: view("mem", () => ({ minRows: 5, minColumns: 30, rows: memoryRows + 2 }), (rect, number, s) => drawMemory(frame, rect, number, state, s, look)),
    net: view("net", () => ({ minRows: minChartHeight, minColumns: 30, rows: memoryRows + 2 }), (rect, number, s) => drawNetwork(frame, rect, number, state, s, look)),
    disks: view("disks", () => ({ minRows: Math.min(4, volumes + 3), minColumns: 26, rows: "grow", weight: 2 }), (rect, number, s) => drawDisks(frame, rect, number, state, s, look)),
    proc: { size: () => ({ minRows: 5, minColumns: 40, rows: "grow", weight: 3 }), draw: (rect, number) => drawProcesses(frame, rect, number, state, look) },
  }
}
