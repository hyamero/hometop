import { drawMeter, type Frame, type Rect, split, text, truncate } from "tui"
import { dataVolume, type Proc, type SystemSample } from "../collectors/system.ts"
import { compactBytes } from "../core/format.ts"
import type { State } from "../state.ts"
import { AMBER, BLUE, colorInk, type Inks, PANEL, PURPLE, TEAL } from "./palette.ts"
import { curve, fillCells, flush } from "./pixels.ts"
import { drawPanel, toneInk } from "./widgets.ts"

const share = (used: number, size: number) => (size > 0 ? (used / size) * 100 : 0)
const gib = (bytes: number) => `${(bytes / 1024 ** 3).toFixed(1)}G`

function percentMeter(frame: Frame, rect: Rect, label: string, used: number, look: Inks, suffix = "") {
  const suffixText = `${Math.round(used)}%`.padStart(4) + suffix
  const meterX = rect.x + label.length + 1
  const meterWidth = Math.max(0, rect.columns - label.length - suffixText.length - 2)
  text(frame, rect.x, rect.y, label, look.muted)
  const tone = toneInk(frame, used)
  drawMeter(frame, { x: meterX, y: rect.y, columns: meterWidth, rows: 1 }, used / 100, { style: tone, track: look.track })
  text(frame, meterX + meterWidth + 1, rect.y, suffixText, tone, rect)
}

function drawCpu(frame: Frame, rect: Rect, state: State, sample: SystemSample, look: Inks) {
  const inner = drawPanel(frame, rect, `CPU ${Math.round(sample.cpuTotal)}%`, look, `${sample.cpuCores.length} cores`)
  const columns = inner.columns >= 60 ? 3 : 2
  const coreRows = Math.ceil(sample.cpuCores.length / columns)
  const slots = split({ ...inner, rows: 1 }, "columns", Array(columns).fill(-1), 2)
  const labelWidth = String(sample.cpuCores.length - 1).length
  sample.cpuCores.forEach((used, index) => {
    const slot = slots[index % columns]
    const row = Math.floor(index / columns)
    if (!slot || row >= inner.rows) return
    percentMeter(frame, { ...slot, y: inner.y + row }, String(index).padStart(labelWidth), used, look)
  })
  const history = { ...inner, y: inner.y + coreRows, rows: inner.rows - coreRows }
  if (history.rows < 2) return
  fillCells(history, PANEL)
  curve(history, state.cpuHistory, 100, BLUE)
  flush(frame, history)
}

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
    text(frame, x, inner.y, "█".repeat(Math.max(0, Math.min(width, inner.x + inner.columns - x))), colorInk(frame, part.color))
    x += width
  }
  if (x < inner.x + inner.columns) text(frame, x, inner.y, "░".repeat(inner.x + inner.columns - x), look.track)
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
    text(frame, slot.x, y, "■ ", entry.color)
    text(frame, slot.x + 2, y, entry.label, look.muted)
    text(frame, slot.x + slot.columns - entry.value.length, y, entry.value, look.plain)
  })
}

function drawNetwork(frame: Frame, rect: Rect, state: State, sample: SystemSample, look: Inks) {
  const inner = drawPanel(frame, rect, "Network", look, `↓${compactBytes(sample.netIn)}/s ↑${compactBytes(sample.netOut)}/s`)
  const peak = Math.max(1, ...state.netHistory.map((point) => Math.max(point.in, point.out)))
  fillCells(inner, PANEL)
  curve(inner, state.netHistory.map((point) => point.in), peak, BLUE)
  curve(inner, state.netHistory.map((point) => point.out), peak, TEAL)
  flush(frame, inner)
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
    const line = row(String(proc.pid), proc.name, proc.cpu.toFixed(1), compactBytes(proc.rss))
    text(frame, inner.x, inner.y + 1 + index, line, look.plain, inner)
  })
}

export function drawSystem(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const body = { x: rect.x + 1, y: rect.y, columns: rect.columns - 2, rows: rect.rows }
  const sample = state.system
  if (!sample) {
    text(frame, body.x, body.y + 1, "collecting system stats…", look.screen)
    return
  }
  const disksHeight = 2 + Math.max(2, sample.volumes.length + (sample.battery ? 1 : 0))
  const coreRows = Math.ceil(sample.cpuCores.length / (body.columns / 2 >= 62 ? 3 : 2))
  const topMin = 2 + Math.max(coreRows, 7)
  const flexible = Math.max(0, body.rows - disksHeight - topMin - 8)
  const topHeight = topMin + Math.floor(flexible / 2)
  const [top, middle, bottom] = split(body, "rows", [topHeight, disksHeight, -1])
  const [cpuRect, memoryRect] = split(top ?? body, "columns", [-1, -1], 1)
  const [networkRect, disksRect] = split(middle ?? body, "columns", [-1, -1], 1)
  if (cpuRect) drawCpu(frame, cpuRect, state, sample, look)
  if (memoryRect) drawMemory(frame, memoryRect, sample, look)
  if (networkRect && networkRect.rows >= 3) drawNetwork(frame, networkRect, state, sample, look)
  if (disksRect && disksRect.rows >= 3) drawDisks(frame, disksRect, sample, look)
  if (bottom && bottom.rows >= 3) drawProcesses(frame, bottom, state, look)
}
