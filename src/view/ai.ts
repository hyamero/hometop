import { type Frame, type Rect, split, text, truncate } from "tui"
import { summarize } from "../core/cost.ts"
import { compactTokens, money } from "../core/format.ts"
import { dayOffset, formatDay, localDay } from "../core/time.ts"
import type { ToolId } from "../core/types.ts"
import { providerFor } from "../providers/index.ts"
import { type State, visibleTools } from "../state.ts"
import { drawChart } from "./chart.ts"
import { colorInk, type Inks, toolColors } from "./palette.ts"
import type { BoxView } from "./boxes.ts"
import { drawBoxFrame, menuButton } from "./frame.ts"
import { hasUsage, limitsFor, meterRow, toolHeading } from "./widgets.ts"

const periods = [
  { label: "today", days: 1 },
  { label: "7 days", days: 7 },
  { label: "30 days", days: 30 },
]

function limitLines(tool: ToolId, state: State): number {
  const { limits } = limitsFor(tool, state)
  if (!limits) return 1
  return limits.windows.length + limits.notes.length
}

function drawToolLimits(frame: Frame, rect: Rect, tool: ToolId, state: State, look: Inks) {
  toolHeading(frame, rect.x, rect.y, tool, state, look, rect)
  const body = { ...rect, y: rect.y + 1, rows: rect.rows - 1 }
  const limits = limitsFor(tool, state).limits
  if (!limits) {
    const note = !providerFor(tool).limits ? "no plan limits" : state.limits[tool] ? "limits unavailable" : "checking limits…"
    if (body.rows > 0) text(frame, body.x, body.y, note, look.faint, body)
    return
  }
  const labelWidth = Math.max(6, ...limits.windows.map((window) => window.label.length + 1))
  limits.windows.forEach((window, index) => {
    if (index < body.rows) meterRow(frame, { ...body, y: body.y + index, rows: 1 }, window, state.now, look, labelWidth)
  })
  limits.notes.forEach((note, index) => {
    const y = body.y + limits.windows.length + index
    if (y < body.y + body.rows) text(frame, body.x, y, note, look.faint, body)
  })
}

const limitColumnWidth = 40
const limitGap = 3

function limitGroups(tools: ToolId[], columns: number): ToolId[][] {
  const perRow = Math.max(1, Math.floor((columns + limitGap) / (limitColumnWidth + limitGap)))
  const groups: ToolId[][] = []
  for (let index = 0; index < tools.length; index += perRow) groups.push(tools.slice(index, index + perRow))
  return groups
}

const groupRows = (group: ToolId[], state: State) => 1 + Math.max(1, ...group.map((tool) => limitLines(tool, state)))

function limitsRows(tools: ToolId[], state: State, columns: number): number {
  const groups = limitGroups(tools, columns - 4)
  return 2 + groups.reduce((sum, group) => sum + groupRows(group, state), 0) + Math.max(0, groups.length - 1)
}

function drawLimitsBox(frame: Frame, rect: Rect, number: number, state: State, tools: ToolId[], look: Inks) {
  const inner = drawBoxFrame(frame, rect, { number, name: "limits", buttons: [menuButton(state)] }, look)
  if (tools.length === 0) {
    text(frame, inner.x, inner.y, "No AI coding tools found (Claude Code, Codex, OpenCode, Gemini CLI, Copilot).", look.faint, inner)
    return
  }
  let y = inner.y
  for (const group of limitGroups(tools, inner.columns)) {
    const height = Math.min(groupRows(group, state), inner.y + inner.rows - y)
    if (height <= 0) return
    const slots = split({ ...inner, y, rows: height }, "columns", group.map(() => -1), limitGap)
    group.forEach((tool, index) => {
      const slot = slots[index]
      if (slot) drawToolLimits(frame, slot, tool, state, look)
    })
    y += height + 1
  }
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

function drawModels(frame: Frame, rect: Rect, number: number, state: State, tools: ToolId[], look: Inks) {
  const inner = drawBoxFrame(frame, rect, { number, name: "models", right: "tokens and API-equivalent cost" }, look)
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

const chartDays = 30
const shortDay = (day: string) => formatDay(day).replace(/ \d{4}$/, "")

export function drawTokenChart(frame: Frame, rect: Rect, number: number, name: string, state: State, tools: ToolId[], look: Inks): void {
  const today = localDay(state.now)
  const days = Array.from({ length: chartDays }, (_, index) => dayOffset(today, index - (chartDays - 1)))
  const usageTools = tools.filter(hasUsage)
  if (usageTools.length === 0) {
    const inner = drawBoxFrame(frame, rect, { number, name }, look)
    text(frame, inner.x, inner.y, state.indexing ? "indexing…" : "no token usage yet", look.faint, inner)
    return
  }
  const shown = new Set(usageTools)
  const entries = (state.usage?.entries ?? []).filter((entry) => shown.has(entry.tool))
  const dayOf = (index: number) => days[index] ?? today
  drawChart(
    frame,
    rect,
    { number, name: `${name} · per day` },
    {
      series: usageTools.map((tool) => ({
        name: providerFor(tool).name,
        color: toolColors[tool],
        values: days.map((day) => summarize(entries, { tool, from: day, to: day }).tokens),
      })),
      format: compactTokens,
      pointLabel: (index) => formatDay(dayOf(index)),
      axis: [shortDay(dayOf(0)), shortDay(dayOf(chartDays / 2)), "today"],
      extra: (index) => {
        const total = summarize(entries, { from: dayOf(index), to: dayOf(index) })
        return [{ label: "total", value: `${compactTokens(total.tokens)} · ${money(total.cost, total.unpriced)}` }]
      },
    },
    look,
  )
}

export function aiBoxes(frame: Frame, state: State, look: Inks): Record<string, BoxView> {
  const tools = visibleTools(state)
  const usageTools = tools.filter(hasUsage)
  return {
    limits: {
      size: (columns) => ({ minRows: 4, minColumns: limitColumnWidth, rows: Math.max(4, limitsRows(tools, state, columns)), weight: 3 }),
      draw: (rect, number) => drawLimitsBox(frame, rect, number, state, tools, look),
    },
    chart: {
      size: () => ({ minRows: 6, minColumns: 30, rows: "grow", weight: 2 }),
      draw: (rect, number) => drawTokenChart(frame, rect, number, "chart", state, usageTools, look),
    },
    models: {
      size: () => ({ minRows: 4, minColumns: 50, rows: 3 + Math.max(1, modelRows(state, tools).length) }),
      draw: (rect, number) => drawModels(frame, rect, number, state, tools, look),
    },
  }
}
