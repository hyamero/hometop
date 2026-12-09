import { type Frame, type Rect, text, widthOf } from "tui"
import { compactTokens } from "../core/format.ts"
import { greeting } from "../core/greeting.ts"
import { summaryAcross } from "./summaries.ts"
import { localDay } from "../core/time.ts"
import { calendarStats } from "../collectors/github.ts"
import { type State, visibleTools } from "../state.ts"
import { clockText } from "./header.ts"
import { BACKGROUND, FAINT, ink, MUTED, WHITE } from "./palette.ts"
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

/** Rows above the baseline, then after `|` the rows that drop below it. Strokes are two pixels wide. */
const wordmarkFont: Record<string, string> = {
  a: "######./#######/.....##/.######/#######/##...##/#######/.######",
  b: "##....../##....../##....../#######./########/##....##/##....##/##....##/##....##/########/#######.",
  c: ".#######/########/##....../##....../##....../##....../########/.#######",
  d: "......##/......##/......##/.#######/########/##....##/##....##/##....##/##....##/########/.#######",
  e: ".######./########/##....##/########/########/##....../########/.######.",
  f: "..#####/.######/.##..../#######/#######/.##..../.##..../.##..../.##..../.##..../.##....",
  g: ".#######/########/##....##/##....##/##....##/##....##/########/.#######|......##/########/#######.",
  h: "##....../##....../##....../#######./########/##....##/##....##/##....##/##....##/##....##/##....##",
  i: "##/##/../##/##/##/##/##/##/##/##",
  j: "...##/...##/...../...##/...##/...##/...##/...##/...##/...##/...##|...##/#####/####.",
  k: "##....../##....../##....../##....##/##...##./##..##../#####.../#####.../##..##../##...##./##....##",
  l: "##/##/##/##/##/##/##/##/##/##/##",
  m: "###########./############/##...##...##/##...##...##/##...##...##/##...##...##/##...##...##/##...##...##",
  n: "#######./########/##....##/##....##/##....##/##....##/##....##/##....##",
  o: ".######./########/##....##/##....##/##....##/##....##/########/.######.",
  p: "#######./########/##....##/##....##/##....##/##....##/########/#######.|##....../##....../##......",
  q: ".#######/########/##....##/##....##/##....##/##....##/########/.#######|......##/......##/......##",
  r: "######./#######/##...../##...../##...../##...../##...../##.....",
  s: ".#######/########/##....../#######./.#######/......##/########/#######.",
  t: ".##..../.##..../#######/#######/.##..../.##..../.##..../.##..../.######/..#####",
  u: "##....##/##....##/##....##/##....##/##....##/##....##/########/.#######",
  v: "##....##/##....##/##....##/##....##/.##..##./.##..##./..####../...##...",
  w: "##...##...##/##...##...##/##...##...##/##...##...##/##...##...##/##...##...##/############/.##########.",
  x: "##....##/.##..##./..####../...##.../...##.../..####../.##..##./##....##",
  y: "##....##/##....##/##....##/##....##/##....##/##....##/########/.#######|......##/########/#######.",
  z: "########/########/.....##./....##../...##.../..##..../########/########",
  "0": ".######./########/##....##/##....##/##....##/##....##/##....##/##....##/##....##/########/.######.",
  "1": "####/####/..##/..##/..##/..##/..##/..##/..##/..##/..##",
  "2": ".######./########/......##/......##/.#######/#######./##....../##....../##....../########/########",
  "3": ".######./########/......##/......##/..######/..######/......##/......##/......##/########/.######.",
  "4": "##....##/##....##/##....##/##....##/########/.#######/......##/......##/......##/......##/......##",
  "5": "########/########/##....../##....../#######./########/......##/......##/......##/########/#######.",
  "6": ".######./#######./##....../##....../#######./########/##....##/##....##/##....##/########/.######.",
  "7": "########/########/......##/......##/......##/......##/......##/......##/......##/......##/......##",
  "8": ".######./########/##....##/##....##/.######./.######./##....##/##....##/##....##/########/.######.",
  "9": ".######./########/##....##/##....##/##....##/########/.#######/......##/......##/.#######/.######.",
  "-": "######/######/....../....../......",
  _: "########/########",
  ".": "##/##",
  " ": "..../....",
}
const unknownWordmarkGlyph = "######/##..##/##..##/##..##/##..##/##..##/##..##/######"
const wordmarkAbove = 11
const wordmarkBelow = 3
const wordmarkHeight = wordmarkAbove + wordmarkBelow
const wordmarkGap = 2

function wordmarkGlyph(char: string): string[] {
  const [above = "", below = ""] = (wordmarkFont[char.toLowerCase()] ?? unknownWordmarkGlyph).split("|")
  const top = above.split("/")
  const bottom = below ? below.split("/") : []
  const blank = ".".repeat(top[0]?.length ?? 0)
  const pad = (count: number) => Array.from({ length: Math.max(0, count) }, () => blank)
  return [...pad(wordmarkAbove - top.length), ...top, ...bottom, ...pad(wordmarkBelow - bottom.length)]
}

export function wordmarkBitmap(name: string): string[] {
  const glyphs = [...name].map(wordmarkGlyph)
  const gap = ".".repeat(wordmarkGap)
  return Array.from({ length: wordmarkHeight }, (_, row) => glyphs.map((rows) => rows[row] ?? "").join(gap))
}

const bitmapWidth = (bitmap: string[]) => bitmap[0]?.length ?? 0

export const bannerColors = { letters: WHITE, stop: 0x39d353 }

export const bannerRows = { small: 4, large: 7 }

type Mark = { bitmap: string[]; stop: number; columns: number; height: number }

/** The big wordmark ends in a two-pixel stop two columns after its last letter; the small one in a single pixel. */
function wordmarkMark(name: string): Mark {
  const bitmap = wordmarkBitmap(name)
  return { bitmap, stop: 2, columns: bitmapWidth(bitmap) + wordmarkGap + 2, height: wordmarkHeight }
}

function smallMark(name: string): Mark {
  const bitmap = bannerBitmap(name)
  return { bitmap, stop: 1, columns: bitmapWidth(bitmap) + 2, height: glyphHeight }
}

function drawMark(mark: Mark, left: number, top: number): void {
  mark.bitmap.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) if (row[x] === "#") block(left + x, top + y, left + x + 1, top + y + 1, bannerColors.letters)
  })
  const stopX = left + mark.columns - mark.stop
  const stopY = top + (mark.height === wordmarkHeight ? wordmarkAbove : glyphHeight) - mark.stop
  block(stopX, stopY, stopX + mark.stop, stopY + mark.stop, bannerColors.stop)
}

const textRoom = 22
const textGap = 5

function pickMark(name: string, rect: Rect): Mark | null {
  const room = rect.rows * 2
  const large = wordmarkMark(name)
  if (large.height <= room && large.columns + textGap + textRoom <= rect.columns) return large
  if (glyphHeight > room) return null
  const small = smallMark(name)
  if (small.columns + textGap + textRoom <= rect.columns) return small
  return smallMark(fittingName(name, rect.columns - 3))
}

function fittingName(name: string, columns: number): string {
  let shown = name
  while (shown.length > 1 && smallMark(shown).columns > columns) shown = shown.slice(0, -1)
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

export function drawBanner(frame: Frame, rect: Rect, state: State, name: string, background = BACKGROUND): void {
  const area = { ...rect, x: rect.x + 1, columns: rect.columns - 1 }
  const mark = pickMark(name, area)
  if (!mark) return
  const top = area.y * 2 + Math.max(0, Math.floor((area.rows * 2 - mark.height) / 2))
  fillCells(area, background)
  drawMark(mark, area.x, top)
  flush(frame, area)
  const right = area.x + mark.columns
  const textX = right + textGap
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

function logoMark(word: string, columns: number): Mark {
  const large = wordmarkMark(word)
  return large.columns <= columns ? large : smallMark(word)
}

export function logoSize(word: string, columns: number): { columns: number; rows: number } {
  const mark = logoMark(word, columns)
  return { columns: mark.columns, rows: Math.ceil(mark.height / 2) }
}

export function drawLogo(frame: Frame, rect: Rect, word: string, background: number): void {
  const mark = logoMark(word, rect.columns)
  const left = rect.x + Math.max(0, Math.floor((rect.columns - mark.columns) / 2))
  fillCells(rect, background)
  drawMark(mark, left, rect.y * 2)
  flush(frame, rect)
}
