import { type Frame, type Rect, text, widthOf } from "tui"
import { greeting } from "../core/greeting.ts"
import { monthName, weekdayName } from "../core/time.ts"
import { tabs } from "../tabs.ts"
import { onClick } from "./clicks.ts"
import type { Inks } from "./palette.ts"

const brand = " hometop "
const tabsStart = widthOf(brand) + 1

export function clockText(now: number): string {
  const date = new Date(now)
  const time = `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`
  return `${weekdayName(now)} ${date.getDate()} ${monthName(now)} ${time}`
}

export function drawHeader(frame: Frame, rect: Rect, tab: number, now: number | null, name: string | null, look: Inks, select: (tab: number) => void): void {
  text(frame, rect.x, rect.y, brand, look.title)
  let x = rect.x + tabsStart
  tabs.forEach((spec, index) => {
    const active = index === tab
    const width = widthOf(spec.label) + 2
    text(frame, x, rect.y, " ", active ? look.tabActive : look.tab)
    text(frame, x + 1, rect.y, spec.label.charAt(0), active ? look.tabActiveHotkey : look.tabHotkey)
    text(frame, x + 2, rect.y, `${spec.label.slice(1)} `, active ? look.tabActive : look.tab)
    if (active && rect.rows > 1) text(frame, x, rect.y + 1, "▔".repeat(width), look.tabUnderline)
    onClick({ x, y: rect.y, columns: width, rows: rect.rows }, () => select(index))
    x += width
  })
  if (now === null) return
  const clock = clockText(now)
  const rightEdge = rect.x + rect.columns - 1
  const prefixes = name ? [`${greeting(now, name)} · `, `${name} · `, ""] : [""]
  const prefix = prefixes.find((candidate) => rightEdge - widthOf(candidate) - widthOf(clock) > x)
  if (prefix === undefined) return
  const clockX = text(frame, rightEdge - widthOf(prefix) - widthOf(clock), rect.y, prefix, look.muted)
  text(frame, clockX, rect.y, clock, look.clock)
}
