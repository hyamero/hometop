import { type Frame, type Rect, text, widthOf } from "tui"
import { compactTokens } from "../core/format.ts"
import { greeting } from "../core/greeting.ts"
import { summaryAcross } from "./summaries.ts"
import { localDay } from "../core/time.ts"
import { calendarStats } from "../collectors/github.ts"
import { type State, visibleTools } from "../state.ts"
import { clockText } from "./header.ts"
import { BACKGROUND, FAINT, ink, MUTED, WHITE } from "./palette.ts"
import { mix } from "../core/color.ts"
import { block, fillCells, flush } from "./pixels.ts"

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

export const bannerColors = {
  top: 0xc8ffd4,
  middle: 0x39d353,
  bottom: 0x0ac7b4,
  highlight: 0xffffff,
  shadow: 0x0b3d2e,
  sparkle: 0xfff1a8,
}

export const bannerRows = { small: 4, large: 7 }

const shadowOffset = (scale: number) => scale
const pixelHeight = (scale: number) => glyphHeight * scale + shadowOffset(scale)
const pixelWidth = (bitmap: string[], scale: number) => bitmapWidth(bitmap) * scale + shadowOffset(scale)

function gradient(share: number): number {
  return share < 0.5
    ? mix(bannerColors.top, bannerColors.middle, share * 2)
    : mix(bannerColors.middle, bannerColors.bottom, (share - 0.5) * 2)
}

const lit = (bitmap: string[], x: number, y: number) => bitmap[y]?.[x] === "#"

function drawLetters(bitmap: string[], left: number, top: number, scale: number): void {
  const height = glyphHeight * scale
  const offset = shadowOffset(scale)
  const each = (paint: (px: number, py: number, x: number, y: number) => void) =>
    bitmap.forEach((row, y) => {
      for (let x = 0; x < row.length; x++) if (lit(bitmap, x, y)) paint(left + x * scale, top + y * scale, x, y)
    })
  each((px, py) => block(px + offset, py + offset, px + offset + scale, py + offset + scale, bannerColors.shadow))
  each((px, py, x, y) => {
    for (let row = 0; row < scale; row++) {
      const topEdge = row === 0 && !lit(bitmap, x, y - 1)
      const color = topEdge ? bannerColors.highlight : gradient((py - top + row) / Math.max(1, height - 1))
      block(px, py + row, px + scale, py + row + 1, color)
    }
  })
}

function sparkle(x: number, y: number, bright: boolean, background: number): void {
  const color = bright ? bannerColors.sparkle : mix(bannerColors.sparkle, background, 0.6)
  block(x, y, x + 1, y + 1, color)
  if (!bright) return
  block(x - 1, y, x, y + 1, mix(color, background, 0.4))
  block(x + 1, y, x + 2, y + 1, mix(color, background, 0.4))
  block(x, y - 1, x + 1, y, mix(color, background, 0.4))
  block(x, y + 1, x + 1, y + 2, mix(color, background, 0.4))
}

const textRoom = 22

function pickScale(name: string, rect: Rect): { scale: number; shown: string } | null {
  for (const scale of [2, 1]) {
    if (pixelHeight(scale) + 1 > rect.rows * 2) continue
    const bitmap = bannerBitmap(name)
    if (pixelWidth(bitmap, scale) + sparkleGap + textRoom <= rect.columns) return { scale, shown: name }
  }
  if (pixelHeight(1) > rect.rows * 2) return null
  return { scale: 1, shown: fittingName(name, rect.columns - 1, 1) }
}

function fittingName(name: string, columns: number, scale: number): string {
  let shown = name
  while (shown.length > 1 && bitmapWidth(bannerBitmap(shown)) * scale > columns) shown = shown.slice(0, -1)
  return shown
}

function todayParts(state: State): string[] {
  const today = localDay(state.now)
  const parts: string[] = []
  const calendar = state.github.calendar
  if (calendar) parts.push(`${calendarStats(calendar, today).current}-day streak`)
  const tokens = summaryAcross(state.usage?.entries ?? [], visibleTools(state), today, today).tokens
  if (tokens > 0) parts.push(`${compactTokens(tokens)} tokens today`)
  return parts
}

let greeted = false

/** The header leaves out the greeting and clock on a frame whose name box already shows them. */
export const bannerGreeted = () => greeted

export function beginBanner(): void {
  greeted = false
}

const sparkleGap = 6
const twinkleMs = 60_000

export function drawBanner(frame: Frame, rect: Rect, state: State, name: string, background = BACKGROUND): void {
  const area = { ...rect, x: rect.x + 1, columns: rect.columns - 1 }
  const picked = pickScale(name, area)
  if (!picked) return
  const { scale, shown } = picked
  const bitmap = bannerBitmap(shown)
  const top = area.y * 2 + Math.max(0, Math.floor((area.rows * 2 - pixelHeight(scale)) / 2))
  fillCells(area, background)
  drawLetters(bitmap, area.x, top, scale)
  const right = area.x + pixelWidth(bitmap, scale)
  const phase = Math.floor(state.now / twinkleMs) % 2
  sparkle(right + 2, top + 1, phase === 0, background)
  sparkle(right + 4, top + pixelHeight(scale) - 2, phase === 1, background)
  flush(frame, area)
  const textX = right + sparkleGap
  const room = area.x + area.columns - textX
  const today = todayParts(state)
  const joined = today.join(" · ")
  const faint = ink(frame, FAINT, background)
  const todayLines = widthOf(joined) <= room || area.rows < 3 ? [joined] : today
  const lines = [
    { text: `${greeting(state.now)},`, style: ink(frame, WHITE, background, true) },
    { text: clockText(state.now), style: ink(frame, MUTED, background) },
    ...todayLines.map((line) => ({ text: line, style: faint })),
  ].filter((line) => line.text !== "")
  const firstY = area.y + Math.max(0, Math.floor((area.rows - lines.length) / 2))
  const fits = lines.every((line) => textX + widthOf(line.text) <= area.x + area.columns)
  if (!fits || firstY + lines.length > area.y + area.rows) return
  lines.forEach((line, index) => text(frame, textX, firstY + index, line.text, line.style))
  greeted = true
}

export function logoSize(word: string, columns: number): { scale: number; columns: number; rows: number } {
  const bitmap = bannerBitmap(word)
  const scale = pixelWidth(bitmap, 2) <= columns ? 2 : 1
  return { scale, columns: pixelWidth(bitmap, scale), rows: Math.ceil(pixelHeight(scale) / 2) }
}

export function drawLogo(frame: Frame, rect: Rect, word: string, now: number, background: number): void {
  const { scale, columns } = logoSize(word, rect.columns)
  const left = rect.x + Math.max(0, Math.floor((rect.columns - columns) / 2))
  fillCells(rect, background)
  drawLetters(bannerBitmap(word), left, rect.y * 2, scale)
  const phase = Math.floor(now / twinkleMs) % 2
  sparkle(left - 2, rect.y * 2 + 1, phase === 0, background)
  sparkle(left + columns + 1, rect.y * 2 + pixelHeight(scale) - 2, phase === 1, background)
  flush(frame, rect)
}
