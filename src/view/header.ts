import { type Frame, type Rect, text, widthOf } from "tui"
import { greeting } from "../core/greeting.ts"
import { monthName, weekdayName } from "../core/time.ts"
import type { Inks } from "./palette.ts"

export const tabLabels = ["1 Overview", "2 System", "3 AI", "4 GitHub"]
const brand = " hometop "
const tabsStart = widthOf(brand) + 1

function tabSpans(): { x: number; width: number }[] {
  let x = tabsStart
  return tabLabels.map((label) => {
    const span = { x, width: widthOf(label) + 2 }
    x += span.width
    return span
  })
}

export function tabAt(x: number): number | null {
  const index = tabSpans().findIndex((span) => x >= span.x && x < span.x + span.width)
  return index === -1 ? null : index
}

export function clockText(now: number): string {
  const date = new Date(now)
  const time = `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`
  return `${weekdayName(now)} ${date.getDate()} ${monthName(now)} ${time}`
}

export function drawHeader(frame: Frame, rect: Rect, tab: number, now: number, name: string | null, look: Inks): void {
  text(frame, rect.x, rect.y, brand, look.title)
  tabSpans().forEach((span, index) => {
    text(frame, span.x, rect.y, ` ${tabLabels[index]} `, index === tab ? look.tabActive : look.tab)
  })
  const clock = clockText(now)
  const hello = name ? `${greeting(now)}, ${name} · ` : ""
  const tabsEnd = tabSpans().at(-1)
  const tabsRight = tabsEnd ? tabsEnd.x + tabsEnd.width : rect.x
  const rightEdge = rect.x + rect.columns - 1
  const helloX = rightEdge - widthOf(hello) - widthOf(clock)
  if (hello && helloX > tabsRight) {
    const clockX = text(frame, helloX, rect.y, hello, look.muted)
    text(frame, clockX, rect.y, clock, look.clock)
    return
  }
  const clockX = rightEdge - widthOf(clock)
  if (clockX > tabsRight) text(frame, clockX, rect.y, clock, look.clock)
}
