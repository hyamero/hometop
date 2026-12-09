import { type Frame, type Rect, text } from "tui"
import { calendarStats } from "../collectors/github.ts"
import { ageText } from "../core/format.ts"
import { formatDay, localDay, monthName } from "../core/time.ts"
import type { State } from "../state.ts"
import { contributionGreens, ink, type Inks, PANEL } from "./palette.ts"
import { contributionGrid, gridLayout, panel } from "./widgets.ts"

const dayLabels = ["", "Mon", "", "Wed", "", "Fri", ""]
const dayLabelWidth = 4

function parseDay(date: string): Date {
  const [year, month, day] = date.split("-").map(Number)
  return new Date(year ?? 0, (month ?? 1) - 1, day ?? 1)
}

function drawMonthLabels(frame: Frame, rect: Rect, state: State, look: Inks, gridLeft: number) {
  const calendar = state.github.calendar
  if (!calendar) return
  const layout = gridLayout(calendar, rect.columns - dayLabelWidth)
  const firstShown = layout.weekCount - layout.shown
  let nextFree = gridLeft
  calendar.days.forEach((day, index) => {
    if (!day.date.endsWith("-01")) return
    const week = Math.floor((layout.leading + index) / 7) - firstShown
    const x = gridLeft + week * layout.weekWidth
    if (week < 0 || x < nextFree) return
    const label = monthName(parseDay(day.date).getTime())
    text(frame, x, rect.y, label, look.faint, rect)
    nextFree = x + label.length + 1
  })
}

export function drawGithub(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const body = { x: rect.x + 1, y: rect.y, columns: rect.columns - 2, rows: rect.rows }
  const { calendar, error, at } = state.github
  if (!calendar) {
    const inner = panel(frame, { ...body, rows: 3 }, "GitHub", look)
    text(frame, inner.x, inner.y, error ? `GitHub unavailable: ${error}` : "loading contributions…", look.faint, inner)
    return
  }
  const stats = calendarStats(calendar, localDay(state.now))
  const age = state.now - at
  const updated = error ? `refresh failed: ${error}` : `updated ${ageText(age)}`
  const inner = panel(frame, body, `GitHub · ${calendar.login}`, look, updated)
  const gridRect = { x: inner.x + dayLabelWidth, y: inner.y + 1, columns: inner.columns - dayLabelWidth, rows: 7 }
  const layout = contributionGrid(frame, gridRect, calendar, look)
  const gridLeft = gridRect.x + gridRect.columns - layout.width
  drawMonthLabels(frame, { ...inner, rows: 1 }, state, look, gridLeft)
  dayLabels.forEach((label, index) => {
    if (label) text(frame, gridLeft - dayLabelWidth, gridRect.y + index, label, look.faint)
  })
  const legendY = gridRect.y + 8
  let x = text(frame, gridLeft, legendY, "less ", look.faint, inner)
  for (const color of contributionGreens) x = text(frame, x, legendY, layout.weekWidth === 3 ? "██ " : "■ ", ink(frame, color, PANEL), inner)
  text(frame, x, legendY, "more", look.faint, inner)
  const rows = [
    ["Total", `${calendar.total.toLocaleString("en-US")} contributions in the last year`],
    ["Current streak", `${stats.current} days`],
    ["Longest streak", `${stats.longest} days`],
    ["Busiest day", stats.busiest ? `${formatDay(stats.busiest.date)} · ${stats.busiest.count} contributions` : "—"],
  ]
  rows.forEach(([label, value], index) => {
    const y = legendY + 2 + index
    if (y >= inner.y + inner.rows) return
    text(frame, gridLeft, y, (label ?? "").padEnd(16), look.muted, inner)
    text(frame, gridLeft + 16, y, value ?? "", look.plain, inner)
  })
}
