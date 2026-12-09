import { type Frame, type Rect, split, text, truncate } from "tui"
import { dataVolume, type Proc, type SystemSample } from "../collectors/system.ts"
import { compactBytes } from "../core/format.ts"
import { sampleEveryMs, type State } from "../state.ts"
import { drawChart } from "./chart.ts"
import { pointerIn, showTip } from "./hover.ts"
import { AMBER, BLUE, colorInk, type Inks, PURPLE, TEAL } from "./palette.ts"
import { drawPanel, thinBar, toneInk } from "./widgets.ts"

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

function drawCpu(frame: Frame, rect: Rect, sample: SystemSample, look: Inks) {
  const inner = drawPanel(frame, rect, `CPU ${Math.round(sample.cpuTotal)}%`, look, `${sample.cpuCores.length} cores`)
  const columns = coreColumns(inner.columns)
  const slots = split({ ...inner, rows: 1 }, "columns", Array(columns).fill(-1), 2)
  const labelWidth = String(sample.cpuCores.length - 1).length
  sample.cpuCores.forEach((used, index) => {
    const slot = slots[index % columns]
    const row = Math.floor(index / columns)
    if (!slot || row >= inner.rows) return
    percentMeter(frame, { ...slot, y: inner.y + row }, String(index).padStart(labelWidth), used, look)
  })
}

const memoryRows = 7
const minChartHeight = 6

const memoryParts = [
  { key: "app", label: "app", color: BLUE },
  { key: "wired", label: "wired", color: AMBER },
  { key: "compressed", label: "compressed", color: PURPLE },
  { key: "cached", label: "cached", color: TEAL },
] as const

function drawMemory(frame: Frame, rect: Rect, sample: SystemSample, look: Inks) {
  const memory = sample.memory
  const inner = drawPanel(frame, rect, `Memory ${gib(memory.used)}/${Math.round(memory.total / 1024 ** 3)}G`, look)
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
}

const clockTime = (ms: number) => new Date(ms).toTimeString().slice(0, 8)

function historyAxis(points: number): string[] {
  const minutes = Math.round((points * sampleEveryMs) / 60_000)
  return minutes >= 2 ? [`-${minutes}m`, `-${Math.round(minutes / 2)}m`, "now"] : ["", "now"]
}

function historySpec(sample: SystemSample, points: number) {
  return {
    pointLabel: (index: number) => clockTime(sample.at - (points - 1 - index) * sampleEveryMs),
    axis: historyAxis(points),
  }
}

function drawHistory(frame: Frame, rect: Rect, state: State, sample: SystemSample, look: Inks) {
  const series = [
    { name: "CPU", color: BLUE, values: state.cpuHistory },
    ...(state.gpuHistory.length > 0 ? [{ name: "GPU", color: PURPLE, values: state.gpuHistory }] : []),
    { name: "MEM", color: TEAL, values: state.memHistory },
  ]
  const points = Math.max(...series.map((entry) => entry.values.length))
  drawChart(frame, rect, "History", { series, ceiling: 100, format: (value) => `${Math.round(value)}%`, ...historySpec(sample, points) }, look)
}

function drawNetwork(frame: Frame, rect: Rect, state: State, sample: SystemSample, look: Inks) {
  const series = [
    { name: "download", legend: `↓ ${compactBytes(sample.netIn)}/s`, color: BLUE, values: state.netHistory.map((point) => point.in) },
    { name: "upload", legend: `↑ ${compactBytes(sample.netOut)}/s`, color: TEAL, values: state.netHistory.map((point) => point.out) },
  ]
  drawChart(frame, rect, "Network", { series, format: (value) => `${compactBytes(value)}/s`, ...historySpec(sample, state.netHistory.length) }, look)
}

export const volumeName = (mount: string) => (mount === dataVolume ? "/" : mount.replace(/^\/Volumes\//, ""))

function drawDisks(frame: Frame, rect: Rect, sample: SystemSample, look: Inks) {
  const inner = drawPanel(frame, rect, "Disks", look)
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
    text(frame, inner.x, row, `battery ${battery.percent}% ${battery.charging ? "charging" : "on battery"}`, look.muted, inner)
  }
}

export function sortedProcesses(processes: Proc[], sort: "cpu" | "mem"): Proc[] {
  return [...processes].sort((a, b) => (sort === "cpu" ? b.cpu - a.cpu : b.rss - a.rss))
}

function drawProcesses(frame: Frame, rect: Rect, state: State, look: Inks) {
  const inner = drawPanel(frame, rect, "Processes", look, `sort: ${state.procSort} · c/m ↑↓`)
  const nameWidth = Math.max(8, inner.columns - 7 - 7 - 8)
  const row = (pid: string, name: string, cpu: string, mem: string) =>
    `${pid.padStart(6)} ${truncate(name, nameWidth).padEnd(nameWidth)}${cpu.padStart(7)}${mem.padStart(8)}`
  text(frame, inner.x, inner.y, row("PID", "NAME", "CPU%", "MEM"), look.faint, inner)
  const rows = sortedProcesses(state.processes, state.procSort).slice(state.procOffset, state.procOffset + inner.rows - 1)
  if (state.processes.length === 0) text(frame, inner.x, inner.y + 1, "loading…", look.faint, inner)
  rows.forEach((proc, index) => {
    const line = { ...inner, y: inner.y + 1 + index, rows: 1 }
    text(frame, line.x, line.y, row(String(proc.pid), proc.name, proc.cpu.toFixed(1), compactBytes(proc.rss)), look.plain, inner)
    if (pointerIn(frame, line)) {
      showTip({
        title: proc.name,
        lines: [
          { label: "pid", value: String(proc.pid) },
          { label: "cpu", value: `${proc.cpu.toFixed(1)}%` },
          { label: "memory", value: compactBytes(proc.rss) },
        ],
      })
    }
  })
}

export function drawSystem(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const body = { x: rect.x + 1, y: rect.y, columns: rect.columns - 2, rows: rect.rows }
  const sample = state.system
  if (!sample) {
    text(frame, body.x, body.y + 1, "collecting system stats…", look.screen)
    return
  }
  const coreRows = Math.ceil(sample.cpuCores.length / coreColumns(Math.floor(body.columns / 2) - 4))
  const topHeight = 2 + Math.max(coreRows, memoryRows)
  const rest = body.rows - topHeight
  const chartHeight = Math.max(minChartHeight, Math.floor(rest / 2))
  const [top, middle, bottom] = split(body, "rows", [topHeight, chartHeight, -1])
  const [cpuRect, memoryRect] = split(top ?? body, "columns", [-1, -1], 1)
  const [historyRect, networkRect] = split(middle ?? body, "columns", [-1, -1], 1)
  const [disksRect, processRect] = split(bottom ?? body, "columns", [-2, -3], 1)
  if (cpuRect) drawCpu(frame, cpuRect, sample, look)
  if (memoryRect) drawMemory(frame, memoryRect, sample, look)
  if (historyRect && historyRect.rows >= minChartHeight) drawHistory(frame, historyRect, state, sample, look)
  if (networkRect && networkRect.rows >= minChartHeight) drawNetwork(frame, networkRect, state, sample, look)
  if (disksRect && disksRect.rows >= 3) drawDisks(frame, disksRect, sample, look)
  if (processRect && processRect.rows >= 3) drawProcesses(frame, processRect, state, look)
}
