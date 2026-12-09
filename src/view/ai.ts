import { type Frame, type Rect, split, text, truncate } from "tui"
import { summarize } from "../core/cost.ts"
import { compactTokens, money } from "../core/format.ts"
import { dayOffset, formatDay, localDay } from "../core/time.ts"
import type { ToolId } from "../core/types.ts"
import { providerFor } from "../providers/index.ts"
import { type State, visibleTools } from "../state.ts"
import { colorInk, type Inks, PANEL, toolColors } from "./palette.ts"
import { block, fillCells, flush } from "./pixels.ts"
import { cardTitle, hasUsage, limitsFor, meterRow, drawPanel } from "./widgets.ts"

const periods = [
  { label: "today", days: 1 },
  { label: "7 days", days: 7 },
  { label: "30 days", days: 30 },
]

function limitLines(tool: ToolId, state: State): number {
  const { limits } = limitsFor(tool, state)
  if (!limits) return providerFor(tool).limits ? 1 : 0
  return limits.windows.length + limits.notes.length
}

function drawLimits(frame: Frame, rect: Rect, tool: ToolId, state: State, look: Inks) {
  const resolved = limitsFor(tool, state)
  const inner = drawPanel(frame, rect, cardTitle(tool, resolved), look)
  const limits = resolved.limits
  if (!limits) {
    const note = !providerFor(tool).limits ? "no plan limits" : state.limits[tool] ? "limits unavailable" : "checking limits…"
    text(frame, inner.x, inner.y, note, look.faint, inner)
    return
  }
  const labelWidth = Math.max(6, ...limits.windows.map((window) => window.label.length + 1))
  limits.windows.forEach((window, index) => {
    if (index < inner.rows) meterRow(frame, { ...inner, y: inner.y + index, rows: 1 }, window.label, window, state.now, look, labelWidth)
  })
  limits.notes.forEach((note, index) => {
    const y = inner.y + limits.windows.length + index
    if (y < inner.y + inner.rows) text(frame, inner.x, y, note, look.faint, inner)
  })
}

type PeriodCell = { tokens: string; cost: string } | null
type ModelRow = { tool: ToolId; model: string; cells: PeriodCell[] }

function modelRows(state: State, tools: ToolId[]): ModelRow[] {
  const today = localDay(state.now)
  const entries = state.usage?.entries ?? []
  const monthStart = dayOffset(today, -29)
  return tools.filter(hasUsage).flatMap((tool) => {
    const models = [...new Set(entries.filter((entry) => entry.tool === tool && entry.day >= monthStart).map((entry) => entry.model))]
    const month = (model: string) => summarize(entries, { tool, model, from: monthStart, to: today }).tokens
    return models
      .sort((a, b) => month(b) - month(a))
      .map((model) => ({
        tool,
        model,
        cells: periods.map(({ days }) => {
          const summary = summarize(entries, { tool, model, from: dayOffset(today, 1 - days), to: today })
          return summary.tokens > 0 ? { tokens: compactTokens(summary.tokens), cost: money(summary.cost, summary.unpriced) } : null
        }),
      }))
  })
}

function drawModels(frame: Frame, rect: Rect, state: State, tools: ToolId[], look: Inks) {
  const inner = drawPanel(frame, rect, "Tokens and API-equivalent cost", look)
  const rows = modelRows(state, tools)
  const toolWidth = 9
  const cellWidth = Math.min(18, Math.floor((inner.columns - toolWidth) / 4))
  const modelWidth = inner.columns - toolWidth - cellWidth * periods.length
  const fullCell = (cell: PeriodCell) => (cell ? `${cell.tokens} ${cell.cost}` : "—")
  const fullFits = rows.every((row) => row.cells.every((cell) => fullCell(cell).length < cellWidth))
  const cellText = (cell: PeriodCell) => (fullFits ? fullCell(cell) : (cell?.tokens ?? "—"))
  const line = (tool: string, model: string, cells: string[]) =>
    tool.padEnd(toolWidth) + truncate(model, modelWidth - 1).padEnd(modelWidth) + cells.map((cell) => cell.padStart(cellWidth)).join("")
  text(frame, inner.x, inner.y, line("tool", "model", periods.map((period) => period.label)), look.faint, inner)
  if (rows.length === 0) text(frame, inner.x, inner.y + 1, state.indexing ? "indexing…" : state.usageError ? `usage unavailable: ${state.usageError}` : "no usage in the last 30 days", look.faint, inner)
  rows.slice(0, inner.rows - 1).forEach((row, index) => {
    const first = index === 0 || rows[index - 1]?.tool !== row.tool
    text(frame, inner.x, inner.y + 1 + index, line(first ? providerFor(row.tool).name : "", row.model, row.cells.map(cellText)), look.plain, inner)
    if (first) text(frame, inner.x, inner.y + 1 + index, providerFor(row.tool).name, colorInk(frame, toolColors[row.tool]), inner)
  })
}

function drawDailyChart(frame: Frame, rect: Rect, state: State, tools: ToolId[], look: Inks) {
  const inner = drawPanel(frame, rect, "Last 30 days", look)
  const today = localDay(state.now)
  const days = Array.from({ length: 30 }, (_, index) => dayOffset(today, index - 29))
  const usageTools = tools.filter(hasUsage)
  const totals = days.map((day) =>
    usageTools.map((tool) => summarize(state.usage?.entries ?? [], { tool, from: day, to: day }).tokens),
  )
  const peak = Math.max(1, ...totals.map((values) => values.reduce((sum, value) => sum + value, 0)))
  const legend = usageTools.map((tool) => ({ tool, name: providerFor(tool).name }))
  let x = inner.x
  for (const entry of legend) {
    x = text(frame, x, inner.y, "■ ", colorInk(frame, toolColors[entry.tool]), inner)
    x = text(frame, x, inner.y, `${entry.name}  `, look.muted, inner)
  }
  const peakLabel = `peak ${compactTokens(peak)}/day`
  text(frame, inner.x + inner.columns - peakLabel.length, inner.y, peakLabel, look.faint, inner)
  const chart = { x: inner.x, y: inner.y + 1, columns: inner.columns, rows: inner.rows - 2 }
  if (chart.rows < 1) return
  fillCells(chart, PANEL)
  const step = Math.max(1, Math.floor(chart.columns / days.length))
  const barWidth = Math.max(1, step - 1)
  const left = chart.x + chart.columns - step * days.length + (step - barWidth)
  const bottom = (chart.y + chart.rows) * 2
  const pixelsTall = chart.rows * 2
  totals.forEach((values, dayIndex) => {
    let top = bottom
    values.forEach((value, toolIndex) => {
      const tool = usageTools[toolIndex]
      if (!tool) return
      const height = Math.round((value / peak) * pixelsTall)
      const barLeft = left + dayIndex * step
      if (barLeft >= chart.x) block(barLeft, top - height, barLeft + barWidth, top, toolColors[tool])
      top -= height
    })
  })
  flush(frame, chart)
  const labelY = inner.y + inner.rows - 1
  const firstDay = days[0] ?? today
  text(frame, Math.max(inner.x, left), labelY, formatDay(firstDay).replace(/ \d{4}$/, ""), look.faint, inner)
  text(frame, inner.x + inner.columns - 5, labelY, "today", look.faint, inner)
}

export function drawAi(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const body = { x: rect.x + 1, y: rect.y, columns: rect.columns - 2, rows: rect.rows }
  const tools = visibleTools(state)
  if (tools.length === 0) {
    text(frame, body.x, body.y + 1, "No AI coding tools found (Claude Code, Codex, OpenCode, Gemini CLI, Copilot).", look.screen, body)
    return
  }
  const perRow = body.columns < 120 ? 2 : Math.max(2, Math.floor(body.columns / 50))
  const groups: ToolId[][] = []
  for (let index = 0; index < tools.length; index += perRow) groups.push(tools.slice(index, index + perRow))
  const groupHeights = groups.map((group) => 2 + Math.max(1, ...group.map((tool) => limitLines(tool, state))))
  const modelsHeight = Math.min(2 + 1 + modelRows(state, tools).length, Math.max(4, Math.floor(body.rows / 3)))
  const [limitsArea, modelsArea, chartArea] = split(body, "rows", [groupHeights.reduce((a, b) => a + b, 0), modelsHeight, -1])
  let y = limitsArea?.y ?? body.y
  groups.forEach((group, index) => {
    const height = groupHeights[index] ?? 3
    const slots = split({ ...body, y, rows: height }, "columns", Array(perRow).fill(-1), 1)
    group.forEach((tool, slotIndex) => {
      const slot = slots[slotIndex]
      if (slot && slot.y + slot.rows <= body.y + body.rows) drawLimits(frame, slot, tool, state, look)
    })
    y += height
  })
  if (modelsArea && modelsArea.rows >= 3) drawModels(frame, modelsArea, state, tools, look)
  if (chartArea && chartArea.rows >= 5) drawDailyChart(frame, chartArea, state, tools, look)
}
