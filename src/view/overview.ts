import { drawMeter, drawSparkline, type Frame, paint, type Rect, split, text } from "tui"
import { type Calendar, type CalendarStats, calendarStats } from "../collectors/github.ts"
import { ageText, compactBytes } from "../core/format.ts"
import { formatDay, localDay } from "../core/time.ts"
import type { ToolId } from "../core/types.ts"
import { displayName } from "../core/greeting.ts"
import { type State, visibleTools } from "../state.ts"
import { bannerRows, drawBanner } from "./banner.ts"
import { BACKGROUND, BLUE, ink, type Inks, MUTED, TEAL, TEXT } from "./palette.ts"
import { curve, fillCells, flush } from "./pixels.ts"
import { cardRows, contributionGrid, gridLayout, drawPanel, toneInk, toolCard, toolLine } from "./widgets.ts"

const wideColumns = 120
const cardMinWidth = 40
const minBandRows = 4
const staleGithubMs = 15 * 60_000

function cardsPerRow(columns: number): number {
  return columns < wideColumns ? 2 : Math.max(2, Math.floor(columns / cardMinWidth))
}

function percent(used: number, size: number): number {
  return size > 0 ? (used / size) * 100 : 0
}

function drawSystemStrip(frame: Frame, rect: Rect, state: State): void {
  const label = ink(frame, MUTED, BACKGROUND)
  const value = ink(frame, TEXT, BACKGROUND)
  const sample = state.system
  if (!sample) {
    text(frame, rect.x, rect.y, "collecting system stats…", label, rect)
    return
  }
  const end = rect.x + rect.columns
  let x = rect.x
  const fits = (width: number) => x + width <= end
  const segment = (name: string, shown: string, style = value) => {
    if (!fits(name.length + shown.length + 1)) return false
    x = text(frame, x, rect.y, `${name} `, label)
    x = text(frame, x, rect.y, shown, style)
    return true
  }
  const gap = () => {
    x += 2
  }
  if (segment("CPU", `${Math.round(sample.cpuTotal)}%`.padStart(4), toneInk(frame, sample.cpuTotal, BACKGROUND)) && fits(9)) {
    drawSparkline(frame, { x: x + 1, y: rect.y, columns: 8, rows: 1 }, state.cpuHistory, { min: 0, max: 100, style: ink(frame, BLUE, BACKGROUND) })
    x += 9
  }
  gap()
  const memory = sample.memory
  const memoryShare = percent(memory.used, memory.total)
  if (segment("MEM", `${(memory.used / 1024 ** 3).toFixed(1)}/${Math.round(memory.total / 1024 ** 3)}G`) && fits(9)) {
    drawMeter(frame, { x: x + 1, y: rect.y, columns: 8, rows: 1 }, memoryShare / 100, {
      style: toneInk(frame, memoryShare, BACKGROUND),
      track: ink(frame, 0x262626, BACKGROUND),
    })
    x += 9
  }
  gap()
  const diskShare = percent(sample.disk.used, sample.disk.size)
  segment("DISK", `${Math.round(diskShare)}%`, toneInk(frame, diskShare, BACKGROUND))
  gap()
  segment("NET", `↓${compactBytes(sample.netIn)} ↑${compactBytes(sample.netOut)}`)
  if (sample.battery) {
    gap()
    segment("BAT", `${sample.battery.percent}%${sample.battery.charging ? "+" : ""}`)
  }
}

function drawGraphBand(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const [cpuRect, netRect] = split(rect, "columns", [-1, -1], 1)
  if (!cpuRect || !netRect) return
  const cpuNow = state.system ? `${Math.round(state.system.cpuTotal)}%` : ""
  const cpuInner = drawPanel(frame, cpuRect, "CPU", look, cpuNow)
  fillCells(cpuInner, 0x0a0a0a)
  curve(cpuInner, state.cpuHistory, 100, BLUE)
  flush(frame, cpuInner)
  const net = state.system ? `↓${compactBytes(state.system.netIn)}/s ↑${compactBytes(state.system.netOut)}/s` : ""
  const netInner = drawPanel(frame, netRect, "Network", look, net)
  const peak = Math.max(1, ...state.netHistory.map((point) => Math.max(point.in, point.out)))
  fillCells(netInner, 0x0a0a0a)
  curve(netInner, state.netHistory.map((point) => point.in), peak, BLUE)
  curve(netInner, state.netHistory.map((point) => point.out), peak, TEAL)
  flush(frame, netInner)
}

function statLines(stats: CalendarStats, total: number, beside: boolean): string[] {
  const busiest = stats.busiest ? [`busiest ${formatDay(stats.busiest.date)} (${stats.busiest.count})`] : []
  const longest = `longest streak ${stats.longest} days`
  if (!beside) return [[longest, ...busiest].join("  ·  ")]
  return [`${total.toLocaleString("en-US")} contributions`, `current streak ${stats.current} days`, longest, ...busiest]
}

const statsColumnWidth = 30

function statsBeside(calendar: Calendar, innerColumns: number): boolean {
  return innerColumns - gridLayout(calendar, innerColumns).width - 3 >= statsColumnWidth
}

function githubHeight(state: State, innerColumns: number): number {
  const { calendar } = state.github
  if (!calendar) return 3
  return statsBeside(calendar, innerColumns) ? 9 : 10
}

function drawGithub(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const { calendar, error, at } = state.github
  if (!calendar) {
    const inner = drawPanel(frame, rect, "GitHub", look)
    const message = error ? `GitHub unavailable: ${error}` : "loading contributions…"
    text(frame, inner.x, inner.y, message, look.faint, inner)
    return
  }
  const stats = calendarStats(calendar, localDay(state.now))
  const age = state.now - at
  const title = `GitHub · ${calendar.total.toLocaleString("en-US")} in the last year${age > staleGithubMs ? ` · updated ${ageText(age)}` : ""}`
  const inner = drawPanel(frame, rect, title, look, `${stats.current} day streak`)
  const gridRows = Math.min(7, inner.rows)
  const beside = statsBeside(calendar, inner.columns)
  const lines = statLines(stats, calendar.total, beside)
  if (beside) lines.forEach((line, index) => text(frame, inner.x, inner.y + index, line, look.faint, inner))
  else if (inner.rows > gridRows) text(frame, inner.x, inner.y + inner.rows - 1, lines[0] ?? "", look.faint, inner)
  contributionGrid(frame, { ...inner, rows: gridRows }, calendar, look)
}

const roomyBandRows = 10

function bannerHeight(spare: number): number {
  if (spare >= bannerRows.large + roomyBandRows) return bannerRows.large
  if (spare >= bannerRows.small + minBandRows) return bannerRows.small
  return 0
}

export function drawOverview(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const body = { x: rect.x + 1, y: rect.y, columns: rect.columns - 2, rows: rect.rows }
  const tools = visibleTools(state)
  const perRow = cardsPerRow(body.columns)
  const carded = tools.slice(0, perRow)
  const lined = tools.slice(perRow)
  const cardHeight = carded.length > 0 ? 2 + Math.max(1, ...carded.map((tool) => cardRows(tool, state).length)) : 0
  const fixed = 1 + cardHeight + lined.length
  const github = githubHeight(state, body.columns - 4)
  const spare = body.rows - fixed - github
  const name = displayName(state.owner, state.github.calendar?.login ?? null)
  const banner = name ? bannerHeight(spare) : 0
  const band = spare - banner >= minBandRows ? spare - banner : 0
  const [strip, bannerRect, cards, lines, graphs, githubRect] = split(body, "rows", [1, banner, cardHeight, lined.length, band, -1])
  if (strip) drawSystemStrip(frame, strip, state)
  if (bannerRect && name && banner > 0) drawBanner(frame, bannerRect, state, name, look)
  if (cards && carded.length > 0) {
    const slots = split(cards, "columns", carded.map(() => -1), 1)
    carded.forEach((tool, index) => {
      const slot = slots[index]
      if (slot) toolCard(frame, slot, tool, state, look)
    })
  }
  if (lines) drawToolLines(frame, lines, lined, state, look)
  if (graphs && band > 0) drawGraphBand(frame, graphs, state, look)
  if (githubRect && githubRect.rows >= 3) drawGithub(frame, githubRect, state, look)
}

function drawToolLines(frame: Frame, rect: Rect, tools: ToolId[], state: State, look: Inks): void {
  tools.forEach((tool, index) => {
    const line = { x: rect.x, y: rect.y + index, columns: rect.columns, rows: 1 }
    paint(frame, line, look.plain)
    toolLine(frame, { ...line, x: line.x + 1, columns: line.columns - 2 }, tool, state, look)
  })
}
