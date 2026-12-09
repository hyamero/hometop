import { drawBox, type Frame, paint, type Rect, text, truncate, widthOf } from "tui"
import type { Calendar } from "../collectors/github.ts"
import { type Summary, summarize } from "../core/cost.ts"
import { compactTokens, meterTone, money, uptimeText } from "../core/format.ts"
import { dayOffset, formatDay, formatReset, localDay, weekdayName } from "../core/time.ts"
import type { LimitWindow, Limits, ToolId } from "../core/types.ts"
import { providerFor } from "../providers/index.ts"
import type { State } from "../state.ts"
import { clockText } from "./header.ts"
import { pointerIn, showTip, type Tip } from "./hover.ts"
import { contributionGreens, type Inks, ink, PANEL, toneColors } from "./palette.ts"

export function toneInk(frame: Frame, usedPercent: number, background = PANEL): number {
  return ink(frame, toneColors[meterTone(usedPercent)], background)
}

const padColumns = (rect: Rect, padding: number): Rect => ({
  x: rect.x + padding,
  y: rect.y,
  columns: Math.max(0, rect.columns - padding * 2),
  rows: rect.rows,
})

export function drawPanel(frame: Frame, rect: Rect, title: string, look: Inks, right = ""): Rect {
  paint(frame, rect, look.plain)
  const inner = drawBox(frame.cells, rect, { border: "rounded", style: look.border, title, titleStyle: look.bold })
  if (right) {
    const label = ` ${right} `
    const x = rect.x + rect.columns - 2 - widthOf(label)
    if (x > rect.x + widthOf(title) + 5) text(frame, x, rect.y, label, look.muted)
  }
  return padColumns(inner, 1)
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

function limitTip(owner: string, window: LimitWindow, now: number): Tip {
  const title = `${owner} · ${window.label}`
  if (hasReset(window, now)) return { title, lines: [{ label: "window", value: "reset, waiting for a new reading" }] }
  const lines = [{ label: "used", value: `${Math.round(window.usedPercent)}%` }]
  if (window.resetsAt !== null) {
    lines.push({ label: "resets", value: clockText(window.resetsAt) }, { label: "in", value: uptimeText((window.resetsAt - now) / 1000) })
  }
  return { title, lines }
}

export function meterRow(
  frame: Frame,
  rect: Rect,
  owner: string,
  window: LimitWindow,
  now: number,
  look: Inks,
  labelWidth = 6,
): void {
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
  if (pointerIn(frame, rect)) showTip(limitTip(owner, window, now))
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
  return summarize(state.usage?.entries ?? [], { tool, from: dayOffset(today, 1 - days), to: today })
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

function usageTip(title: string, summary: Summary): Tip {
  const tokens = [
    { label: "input", value: summary.input },
    { label: "output", value: summary.output },
    { label: "cache write", value: summary.cacheWrite },
    { label: "cache read", value: summary.cacheRead },
    { label: "reasoning", value: summary.reasoning },
  ].filter((line) => line.value > 0)
  return {
    title,
    lines: [
      ...tokens.map((line) => ({ label: line.label, value: compactTokens(line.value) })),
      { label: "total", value: compactTokens(summary.tokens) },
      { label: "cost", value: money(summary.cost, summary.unpriced) },
    ],
  }
}

export function usageText(summary: Summary): string {
  return `${compactTokens(summary.tokens).padStart(6)} tok  ${money(summary.cost, summary.unpriced)}`
}

export function toolCard(frame: Frame, rect: Rect, tool: ToolId, state: State, look: Inks): void {
  const inner = drawPanel(frame, rect, cardTitle(tool, limitsFor(tool, state)), look)
  const name = providerFor(tool).name
  cardRows(tool, state).forEach((row, index) => {
    if (index >= inner.rows) return
    const line = { ...inner, y: inner.y + index, rows: 1 }
    if (row.kind === "window") meterRow(frame, line, name, row.window, state.now, look)
    if (row.kind === "usage") {
      text(frame, line.x, line.y, row.label, look.muted)
      text(frame, line.x + 6, line.y, truncate(usageText(row.summary), Math.max(0, line.columns - 6)), look.plain)
      if (pointerIn(frame, line)) showTip(usageTip(`${name} · ${row.label}`, row.summary))
    }
    if (row.kind === "note") text(frame, line.x, line.y, truncate(row.text, line.columns), look.faint)
  })
}

function tightestWindow(limits: Limits | null): LimitWindow | null {
  if (!limits) return null
  return limits.windows.reduce<LimitWindow | null>((top, window) => (!top || window.usedPercent > top.usedPercent ? window : top), null)
}

export function toolLine(frame: Frame, rect: Rect, tool: ToolId, state: State, look: Inks): void {
  let x = text(frame, rect.x, rect.y, providerFor(tool).name.padEnd(10), look.bold, rect)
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
