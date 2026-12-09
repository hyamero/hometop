import { type Frame, type Rect, text, truncate } from "tui"
import type { Calendar } from "../collectors/github.ts"
import type { Summary } from "../core/cost.ts"
import { summaryOf } from "./summaries.ts"
import { compactTokens, meterTone, money } from "../core/format.ts"
import { dayOffset, formatDay, formatReset, localDay, weekdayName } from "../core/time.ts"
import type { LimitWindow, Limits, ToolId } from "../core/types.ts"
import { providerFor } from "../providers/index.ts"
import type { State } from "../state.ts"
import { pointerIn, showTip } from "./hover.ts"
import { mix } from "../core/color.ts"
import { heatColor } from "./braille.ts"
import { block, flushPainted } from "./pixels.ts"
import { AMBER, BLUE, contributionGreens, type Inks, ink, PANEL, RED, toneColors, toolColors } from "./palette.ts"

export function toneInk(frame: Frame, usedPercent: number, background = PANEL): number {
  return ink(frame, toneColors[meterTone(usedPercent)], background)
}



const meterCell = "⣿"
const temperatureStops = [
  { at: 40, color: BLUE },
  { at: 70, color: AMBER },
  { at: 90, color: RED },
]

/** btop's dotted meter: each filled cell takes its colour from where it sits, so a full meter runs green to red. */
export function dotMeter(frame: Frame, rect: Rect, share: number, look: Inks): void {
  const filled = Math.round(Math.max(0, Math.min(1, share)) * rect.columns)
  for (let cell = 0; cell < rect.columns; cell++) {
    const style = cell < filled ? ink(frame, heatColor(rect.columns > 1 ? cell / (rect.columns - 1) : 0), PANEL) : look.track
    text(frame, rect.x + cell, rect.y, meterCell, style)
  }
}

export function tempColor(celsius: number): number {
  const first = temperatureStops[0]
  if (!first || celsius <= first.at) return first?.color ?? BLUE
  for (let index = 1; index < temperatureStops.length; index++) {
    const from = temperatureStops[index - 1]
    const to = temperatureStops[index]
    if (from && to && celsius <= to.at) return mix(from.color, to.color, (celsius - from.at) / (to.at - from.at))
  }
  return temperatureStops[temperatureStops.length - 1]?.color ?? RED
}

export function thinBar(frame: Frame, rect: Rect, share: number, fill: number, track: number): void {
  const halves = Math.round(Math.max(0, Math.min(1, share)) * rect.columns * 2)
  const full = Math.floor(halves / 2)
  const half = halves % 2 === 1 ? "╸" : ""
  const x = text(frame, rect.x, rect.y, "━".repeat(full) + half, fill)
  text(frame, x, rect.y, "─".repeat(Math.max(0, rect.columns - full - half.length)), track)
}

const percentWidth = 4
const resetWidth = 8

const hasReset = (window: LimitWindow, now: number) => window.resetsAt !== null && window.resetsAt <= now

function percentText(window: LimitWindow, now: number): string {
  return (hasReset(window, now) ? "—" : `${Math.round(window.usedPercent)}%`).padStart(percentWidth)
}

export function meterRow(frame: Frame, rect: Rect, window: LimitWindow, now: number, look: Inks, labelWidth = 6): void {
  const label = window.label
  const end = rect.x + rect.columns
  text(frame, rect.x, rect.y, truncate(label, labelWidth - 1), look.muted)
  const meterX = rect.x + labelWidth
  const meterWidth = Math.max(0, end - meterX - percentWidth - resetWidth - 3)
  const reset = hasReset(window, now)
  const tone = reset ? look.faint : toneInk(frame, window.usedPercent)
  thinBar(frame, { x: meterX, y: rect.y, columns: meterWidth, rows: 1 }, reset ? 0 : window.usedPercent / 100, tone, look.track)
  text(frame, meterX + meterWidth + 1, rect.y, percentText(window, now), tone)
  const resetText = formatReset(now, window.resetsAt)
  if (resetText) text(frame, end - resetWidth, rect.y, `↻ ${resetText}`, look.faint)
}

type ResolvedLimits = { limits: Limits | null; fromLogs: boolean; stale: boolean; error: string | null }

export function limitsFor(tool: ToolId, state: State): ResolvedLimits {
  const probed = state.limits[tool]
  if (probed?.value) return { limits: probed.value, fromLogs: false, stale: probed.error !== null, error: probed.error }
  const logged = tool === "codex" ? state.usage?.codexLimits : null
  if (logged) return { limits: logged.limits, fromLogs: true, stale: false, error: probed?.error ?? null }
  return { limits: null, fromLogs: false, stale: false, error: probed?.error ?? null }
}

export function overviewWindows(limits: Limits): LimitWindow[] {
  const timed = limits.windows.filter((window) => window.id === "5h" || window.id === "week")
  if (timed.length > 0) return timed
  const first = limits.windows.find((window) => window.id === "premium") ?? limits.windows[0]
  return first ? [first] : []
}

export const capitalize = (value: string) => value.charAt(0).toUpperCase() + value.slice(1)

export function cardTitle(tool: ToolId, resolved: ResolvedLimits): string {
  const parts = [providerFor(tool).name]
  if (resolved.limits?.plan) parts.push(capitalize(resolved.limits.plan))
  if (resolved.fromLogs) parts.push("from logs")
  if (resolved.stale) parts.push("stale")
  return parts.join(" · ")
}

export function hasUsage(tool: ToolId): boolean {
  return Boolean(providerFor(tool).usage)
}

export function toolSummary(state: State, tool: ToolId, days: number): Summary {
  const today = localDay(state.now)
  return summaryOf(state.usage?.entries ?? [], { tool, from: dayOffset(today, 1 - days), to: today })
}

type CardRow =
  | { kind: "window"; window: LimitWindow }
  | { kind: "usage"; label: string; summary: Summary }
  | { kind: "note"; text: string }

function indexingNote(state: State): string | null {
  if (!state.indexing) return null
  const share = state.indexing.total > 0 ? state.indexing.done / state.indexing.total : 0
  return `indexing… ${Math.floor(share * 100)}%`
}

export function cardRows(tool: ToolId, state: State): CardRow[] {
  const rows: CardRow[] = []
  const resolved = limitsFor(tool, state)
  if (resolved.limits) {
    for (const window of overviewWindows(resolved.limits)) rows.push({ kind: "window", window })
  } else if (providerFor(tool).limits) {
    rows.push({ kind: "note", text: state.limits[tool] ? "limits unavailable" : "checking limits…" })
  }
  if (!hasUsage(tool)) return rows
  const hasEntries = state.usage?.entries.some((entry) => entry.tool === tool) ?? false
  const indexing = indexingNote(state)
  if (!hasEntries && indexing) rows.push({ kind: "note", text: indexing })
  else if (!hasEntries && state.usageError) rows.push({ kind: "note", text: "usage unavailable" })
  else if (state.usage) {
    rows.push({ kind: "usage", label: "today", summary: toolSummary(state, tool, 1) })
    rows.push({ kind: "usage", label: "week", summary: toolSummary(state, tool, 7) })
  }
  return rows
}

export function usageText(summary: Summary): string {
  return `${compactTokens(summary.tokens).padStart(6)} tok  ${money(summary.cost, summary.unpriced)}`
}

export function toolHeading(frame: Frame, x: number, y: number, tool: ToolId, state: State, look: Inks, clip: Rect): void {
  const resolved = limitsFor(tool, state)
  const name = providerFor(tool).name
  const next = text(frame, x, y, name, ink(frame, toolColors[tool], PANEL, true), clip)
  const extra = cardTitle(tool, resolved).slice(name.length)
  if (extra) text(frame, next, y, extra, look.muted, clip)
}

export function toolSection(frame: Frame, rect: Rect, tool: ToolId, state: State, look: Inks): void {
  toolHeading(frame, rect.x, rect.y, tool, state, look, rect)
  cardRows(tool, state).forEach((row, index) => {
    if (index + 1 >= rect.rows) return
    const line = { ...rect, y: rect.y + 1 + index, rows: 1 }
    if (row.kind === "window") meterRow(frame, line, row.window, state.now, look)
    if (row.kind === "usage") {
      text(frame, line.x, line.y, row.label, look.muted)
      text(frame, line.x + 6, line.y, truncate(usageText(row.summary), Math.max(0, line.columns - 6)), look.plain)
    }
    if (row.kind === "note") text(frame, line.x, line.y, truncate(row.text, line.columns), look.faint)
  })
}

function tightestWindow(limits: Limits | null): LimitWindow | null {
  if (!limits) return null
  return limits.windows.reduce<LimitWindow | null>((top, window) => (!top || window.usedPercent > top.usedPercent ? window : top), null)
}

export function toolLine(frame: Frame, rect: Rect, tool: ToolId, state: State, look: Inks): void {
  let x = text(frame, rect.x, rect.y, providerFor(tool).name.padEnd(10), ink(frame, toolColors[tool], PANEL, true), rect)
  const tightest = tightestWindow(limitsFor(tool, state).limits)
  if (tightest) {
    x = text(frame, x, rect.y, `${tightest.label} `, look.muted, rect)
    const tone = hasReset(tightest, state.now) ? look.faint : toneInk(frame, tightest.usedPercent)
    x = text(frame, x, rect.y, percentText(tightest, state.now), tone, rect)
    const reset = formatReset(state.now, tightest.resetsAt)
    if (reset) x = text(frame, x + 2, rect.y, `↻ ${reset}`, look.faint, rect)
  }
  if (hasUsage(tool) && state.usage) {
    x = text(frame, x + 3, rect.y, "today ", look.muted, rect)
    text(frame, x, rect.y, usageText(toolSummary(state, tool, 1)).trim(), look.plain, rect)
  }
}

type WeekStyle = { width: number; glyph: string }
const narrowWeek: WeekStyle = { width: 2, glyph: "■" }
const squareWeek: WeekStyle = { width: 3, glyph: "██" }

export type GridLayout = { leading: number; weekCount: number; shown: number; week: WeekStyle; width: number }

function dayStart(date: string): number {
  const [year, month, day] = date.split("-").map(Number)
  return new Date(year ?? 0, (month ?? 1) - 1, day ?? 1).getTime()
}

const weekdayOf = (date: string) => new Date(dayStart(date)).getDay()

export function gridLayout(calendar: Calendar, columns: number): GridLayout {
  const first = calendar.days[0]
  const leading = first ? weekdayOf(first.date) : 0
  const weekCount = Math.ceil((leading + calendar.days.length) / 7)
  const week = columns >= weekCount * squareWeek.width ? squareWeek : narrowWeek
  const shown = Math.min(weekCount, Math.floor(columns / week.width))
  return { leading, weekCount, shown, week, width: shown * week.width - 1 }
}

const squarePixels = 2
const squarePitch = 3
export const pixelGridRows = Math.ceil((7 * squarePitch - 1) / 2)

/** Squares drawn in half-block pixels, so every square has a gap above and below it as well as beside it. */
export function contributionPixels(frame: Frame, rect: Rect, calendar: Calendar): void {
  const first = calendar.days[0]
  const leading = first ? weekdayOf(first.date) : 0
  const weekCount = Math.ceil((leading + calendar.days.length) / 7)
  const shown = Math.min(weekCount, Math.floor((rect.columns + 1) / squarePitch))
  const left = rect.x + rect.columns - (shown * squarePitch - 1)
  const firstShown = weekCount - shown
  calendar.days.forEach((entry, index) => {
    const slot = leading + index
    const week = Math.floor(slot / 7) - firstShown
    if (week < 0) return
    const x = left + week * squarePitch
    const y = rect.y * 2 + (slot % 7) * squarePitch
    block(x, y, x + squarePixels, y + squarePixels, contributionGreens[entry.level] ?? contributionGreens[0])
    const cell = { x, y: Math.floor(y / 2), columns: squarePixels, rows: y % 2 === 0 ? 1 : 2 }
    if (pointerIn(frame, cell)) {
      showTip({
        title: `${weekdayName(dayStart(entry.date))} ${formatDay(entry.date)}`,
        lines: [{ label: entry.count === 1 ? "contribution" : "contributions", value: String(entry.count), color: contributionGreens[entry.level] }],
      })
    }
  })
  flushPainted(frame, rect)
}

export function contributionGrid(frame: Frame, rect: Rect, calendar: Calendar, look: Inks): GridLayout {
  const layout = gridLayout(calendar, rect.columns)
  const rightAlignedX = rect.x + rect.columns - layout.width
  const firstShown = layout.weekCount - layout.shown
  const styles = contributionGreens.map((color) => ink(frame, color, PANEL))
  calendar.days.forEach((entry, index) => {
    const slot = layout.leading + index
    const week = Math.floor(slot / 7) - firstShown
    const weekdayRow = slot % 7
    if (week < 0 || weekdayRow >= rect.rows) return
    const cell = { x: rightAlignedX + week * layout.week.width, y: rect.y + weekdayRow, columns: layout.week.width - 1, rows: 1 }
    text(frame, cell.x, cell.y, layout.week.glyph, styles[entry.level] ?? look.faint)
    if (pointerIn(frame, cell)) {
      showTip({
        title: `${weekdayName(dayStart(entry.date))} ${formatDay(entry.date)}`,
        lines: [{ label: entry.count === 1 ? "contribution" : "contributions", value: String(entry.count), color: contributionGreens[entry.level] }],
      })
    }
  })
  return layout
}
