import { type Frame, type Rect, text, widthOf } from "tui"
import { compactTokens } from "../core/format.ts"
import { greeting } from "../core/greeting.ts"
import { summarize } from "../core/cost.ts"
import { localDay } from "../core/time.ts"
import { calendarStats } from "../collectors/github.ts"
import { type State, visibleTools } from "../state.ts"
import { contributionGreens, type Inks, PANEL, TEAL } from "./palette.ts"
import { block, fillCells, flush, mix } from "./pixels.ts"
import { drawPanel } from "./widgets.ts"

const font: Record<string, string> = {
  a: ".##./#..#/####/#..#/#..#",
  b: "###./#..#/###./#..#/###.",
  c: ".###/#.../#.../#.../.###",
  d: "###./#..#/#..#/#..#/###.",
  e: "####/#.../###./#.../####",
  f: "####/#.../###./#.../#...",
  g: ".###/#.../#.##/#..#/.###",
  h: "#..#/#..#/####/#..#/#..#",
  i: "###/.#./.#./.#./###",
  j: "..##/...#/...#/#..#/.##.",
  k: "#..#/#.#./##../#.#./#..#",
  l: "#.../#.../#.../#.../####",
  m: "#...#/##.##/#.#.#/#...#/#...#",
  n: "#..#/##.#/#.##/#..#/#..#",
  o: ".##./#..#/#..#/#..#/.##.",
  p: "###./#..#/###./#.../#...",
  q: ".##./#..#/#..#/#.#./.#.#",
  r: "###./#..#/###./#.#./#..#",
  s: ".###/#.../.##./...#/###.",
  t: "###/.#./.#./.#./.#.",
  u: "#..#/#..#/#..#/#..#/.##.",
  v: "#...#/#...#/.#.#./.#.#./..#..",
  w: "#...#/#...#/#.#.#/##.##/#...#",
  x: "#..#/#..#/.##./#..#/#..#",
  y: "#.#/#.#/.#./.#./.#.",
  z: "####/...#/.##./#.../####",
  "0": ".##./#.##/##.#/#..#/.##.",
  "1": ".#./##./.#./.#./###",
  "2": "###./...#/.##./#.../####",
  "3": "###./...#/.##./...#/###.",
  "4": "#..#/#..#/####/...#/...#",
  "5": "####/#.../###./...#/###.",
  "6": ".##./#.../###./#..#/.##.",
  "7": "####/...#/..#./.#../.#..",
  "8": ".##./#..#/.##./#..#/.##.",
  "9": ".##./#..#/.###/...#/.##.",
  "-": ".../.../###/.../...",
  _: "..../..../..../..../####",
  ".": "././././#",
  " ": "../../../../..",
}
const unknownGlyph = "###/#.#/#.#/#.#/###"
const glyphHeight = 5

function glyph(char: string): string[] {
  return (font[char.toLowerCase()] ?? unknownGlyph).split("/")
}

export function bannerBitmap(name: string): string[] {
  const glyphs = [...name].map(glyph)
  return Array.from({ length: glyphHeight }, (_, row) => glyphs.map((rows) => rows[row] ?? "").join("."))
}

const bitmapWidth = (bitmap: string[]) => bitmap[0]?.length ?? 0

function fittingName(name: string, columns: number, scale: number): string {
  let shown = name
  while (shown.length > 1 && bitmapWidth(bannerBitmap(shown)) * scale > columns) shown = shown.slice(0, -1)
  return shown
}

function drawBitmap(bitmap: string[], left: number, top: number, scale: number) {
  const width = bitmapWidth(bitmap)
  const from = contributionGreens[3]
  bitmap.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      if (row[x] !== "#") continue
      const color = mix(from, TEAL, width > 1 ? x / (width - 1) : 0)
      const px = left + x * scale
      const py = top + y * scale
      block(px, py, px + scale, py + scale, color)
    }
  })
}

export const bannerRows = { small: 5, large: 7 }

function todayLine(state: State): string {
  const today = localDay(state.now)
  const parts: string[] = []
  const calendar = state.github.calendar
  if (calendar) parts.push(`${calendarStats(calendar, today).current}-day streak`)
  const shown = new Set(visibleTools(state))
  const entries = (state.usage?.entries ?? []).filter((entry) => shown.has(entry.tool))
  const tokens = summarize(entries, { from: today, to: today }).tokens
  if (tokens > 0) parts.push(`${compactTokens(tokens)} tokens today`)
  return parts.join(" · ")
}

export function drawBanner(frame: Frame, rect: Rect, state: State, name: string, look: Inks): void {
  const inner = drawPanel(frame, rect, "", look)
  const scale = inner.rows >= glyphHeight ? 2 : 1
  const shown = fittingName(name, inner.columns, scale)
  const bitmap = bannerBitmap(shown)
  const nameColumns = bitmapWidth(bitmap) * scale
  const pixelTop = inner.y * 2 + Math.max(0, Math.floor((inner.rows * 2 - glyphHeight * scale) / 2))
  fillCells(inner, PANEL)
  drawBitmap(bitmap, inner.x, pixelTop, scale)
  flush(frame, inner)
  const textX = inner.x + nameColumns + 4
  const lines = [`${greeting(state.now)},`, todayLine(state)].filter((line) => line !== "")
  const firstY = inner.y + Math.max(0, Math.floor((inner.rows - lines.length) / 2))
  lines.forEach((line, index) => {
    if (textX + widthOf(line) <= inner.x + inner.columns) text(frame, textX, firstY + index, line, index === 0 ? look.bold : look.faint)
  })
}
