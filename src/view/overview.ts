import { type Frame, type Rect, split, text } from "tui"
import { type Calendar, type CalendarStats, calendarStats } from "../collectors/github.ts"
import { ageText } from "../core/format.ts"
import { displayName } from "../core/greeting.ts"
import { formatDay, localDay } from "../core/time.ts"
import type { ToolId } from "../core/types.ts"
import { type State, visibleTools } from "../state.ts"
import { drawTokenChart } from "./ai.ts"
import { bannerRows, drawBanner } from "./banner.ts"
import type { BoxSize, BoxView } from "./boxes.ts"
import { drawBoxFrame, menuButton } from "./frame.ts"
import { drawMachineRows, machineRowCount, machineRowsShown, machineTitle, maxRowHeight } from "./machine.ts"
import { type Inks, PANEL } from "./palette.ts"
import { cardRows, contributionGrid, contributionPixels, gridLayout, hasUsage, pixelGridRows, toolLine, toolSection } from "./widgets.ts"

const bannerBesideColumns = 96
const machineColumns = { least: 56, most: 72 }
const sectionWidth = 30
const sectionGap = 3
const staleGithubMs = 15 * 60_000
const statsColumnWidth = 30
const frameRows = 2
const tokenChartRows = 11
const pixelGridColumns = 120
const usesPixelGrid = (innerColumns: number) => innerColumns >= pixelGridColumns

function bannerBeside(state: State, innerColumns: number): boolean {
  return displayName(state.owner, state.github.calendar?.login ?? null) !== null && innerColumns >= bannerBesideColumns
}

function macSize(state: State, columns: number): BoxSize {
  const rows = machineRowCount(state)
  const tallest = Math.max(rows * maxRowHeight, bannerBeside(state, columns - 4) ? bannerRows.large : 0)
  return { minRows: frameRows + Math.min(rows, machineRowsShown.least), minColumns: 40, rows: "grow", maxRows: frameRows + tallest }
}

function drawMac(frame: Frame, rect: Rect, number: number, state: State, look: Inks): void {
  const inner = drawBoxFrame(frame, rect, { number, name: "mac", buttons: [menuButton(state)], right: machineTitle(state.system) }, look)
  const name = displayName(state.owner, state.github.calendar?.login ?? null)
  if (!name || !bannerBeside(state, inner.columns)) {
    drawMachineRows(frame, inner, state, look)
    return
  }
  const machineWidth = Math.max(machineColumns.least, Math.min(machineColumns.most, Math.floor(inner.columns * 0.45)))
  const [bannerRect, machineRect] = split(inner, "columns", [-1, machineWidth], 2)
  if (bannerRect) drawBanner(frame, bannerRect, state, name, PANEL)
  if (machineRect) drawMachineRows(frame, machineRect, state, look)
}

function sectionRows(tools: ToolId[], state: State): number {
  return 1 + Math.max(0, ...tools.map((tool) => cardRows(tool, state).length))
}

const sectionsPerRow = (innerColumns: number) => Math.max(1, Math.floor((innerColumns + sectionGap) / (sectionWidth + sectionGap)))

function aiRows(state: State, tools: ToolId[], columns: number): number {
  if (tools.length === 0) return frameRows + 1
  const perRow = sectionsPerRow(columns - 4)
  const rest = tools.length - perRow
  return frameRows + sectionRows(tools.slice(0, perRow), state) + (rest > 0 ? 1 + rest : 0)
}

function drawAiBox(frame: Frame, rect: Rect, number: number, state: State, tools: ToolId[], look: Inks): void {
  const inner = drawBoxFrame(frame, rect, { number, name: "ai" }, look)
  if (tools.length === 0) {
    text(frame, inner.x, inner.y, "No AI coding tools found (Claude Code, Codex, OpenCode, Gemini CLI, Copilot).", look.faint, inner)
    return
  }
  const perRow = sectionsPerRow(inner.columns)
  const sectioned = tools.slice(0, perRow)
  const rest = tools.slice(perRow)
  const height = sectionRows(sectioned, state)
  const restRows = rest.length > 0 ? 1 + rest.length : 0
  if (height + Math.min(restRows, 2) > inner.rows) {
    drawToolLines(frame, inner, tools, state, look)
    return
  }
  const slots = split({ ...inner, rows: height }, "columns", sectioned.map(() => -1), sectionGap)
  sectioned.forEach((tool, index) => {
    const slot = slots[index]
    if (slot) toolSection(frame, slot, tool, state, look)
  })
  if (rest.length > 0) drawToolLines(frame, { ...inner, y: inner.y + height + 1, rows: inner.rows - height - 1 }, rest, state, look)
}

function drawToolLines(frame: Frame, rect: Rect, tools: ToolId[], state: State, look: Inks): void {
  const lined = tools.length > rect.rows ? tools.slice(0, Math.max(0, rect.rows - 1)) : tools
  lined.forEach((tool, index) => toolLine(frame, { ...rect, y: rect.y + index, rows: 1 }, tool, state, look))
  if (lined.length < tools.length) text(frame, rect.x, rect.y + lined.length, `+${tools.length - lined.length} more`, look.faint, rect)
}

function statLines(stats: CalendarStats, total: number, beside: boolean): string[] {
  const busiest = stats.busiest ? [`busiest ${formatDay(stats.busiest.date)} (${stats.busiest.count})`] : []
  const longest = `longest streak ${stats.longest} days`
  if (!beside) return [[longest, ...busiest].join("  ·  ")]
  return [`${total.toLocaleString("en-US")} contributions`, `current streak ${stats.current} days`, longest, ...busiest]
}

function statsBeside(calendar: Calendar, innerColumns: number): boolean {
  return innerColumns - gridLayout(calendar, innerColumns).width - 3 >= statsColumnWidth
}

function githubRows(state: State, columns: number): number {
  const { calendar } = state.github
  if (!calendar) return 3
  if (usesPixelGrid(columns - 4)) return frameRows + pixelGridRows
  return statsBeside(calendar, columns - 4) ? 9 : 10
}

function drawGithub(frame: Frame, rect: Rect, number: number, state: State, look: Inks): void {
  const { calendar, error, at } = state.github
  if (!calendar) {
    const inner = drawBoxFrame(frame, rect, { number, name: "github" }, look)
    text(frame, inner.x, inner.y, error ? `GitHub unavailable: ${error}` : "loading contributions…", look.faint, inner)
    return
  }
  const stats = calendarStats(calendar, localDay(state.now))
  const age = state.now - at
  const right = `${calendar.total.toLocaleString("en-US")} this year · ${stats.current} day streak${age > staleGithubMs ? ` · ${ageText(age)} old` : ""}`
  const inner = drawBoxFrame(frame, rect, { number, name: "github", right }, look)
  if (usesPixelGrid(inner.columns)) {
    statLines(stats, calendar.total, true).forEach((line, index) => text(frame, inner.x, inner.y + index, line, look.faint, inner))
    const gridX = inner.x + statsColumnWidth + 3
    contributionPixels(frame, { x: gridX, y: inner.y, columns: inner.x + inner.columns - gridX, rows: Math.min(pixelGridRows, inner.rows) }, calendar)
    return
  }
  const gridRows = Math.min(7, inner.rows)
  const beside = statsBeside(calendar, inner.columns)
  const lines = statLines(stats, calendar.total, beside)
  if (beside) lines.forEach((line, index) => text(frame, inner.x, inner.y + index, line, look.faint, inner))
  else if (inner.rows > gridRows) text(frame, inner.x, inner.y + inner.rows - 1, lines[0] ?? "", look.faint, inner)
  contributionGrid(frame, { ...inner, rows: gridRows }, calendar, look)
}

export function overviewBoxes(frame: Frame, state: State, look: Inks): Record<string, BoxView> {
  const tools = visibleTools(state)
  return {
    mac: { size: (columns) => macSize(state, columns), draw: (rect, number) => drawMac(frame, rect, number, state, look) },
    ai: {
      size: (columns) => ({ minRows: frameRows + Math.max(1, Math.min(tools.length, 5)), minColumns: sectionWidth + 2, rows: aiRows(state, tools, columns), weight: 3 }),
      draw: (rect, number) => drawAiBox(frame, rect, number, state, tools, look),
    },
    tokens: {
      size: () => ({ minRows: 6, minColumns: 30, rows: "grow", maxRows: tokenChartRows, weight: 2 }),
      draw: (rect, number) => drawTokenChart(frame, rect, number, "tokens", state, tools.filter(hasUsage), look),
    },
    github: {
      size: (columns) => {
        const rows = githubRows(state, columns)
        return { minRows: rows, minColumns: 40, rows }
      },
      draw: (rect, number) => drawGithub(frame, rect, number, state, look),
    },
  }
}
