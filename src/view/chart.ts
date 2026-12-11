import { type Frame, type Rect, text, widthOf } from "tui"
import { pointerIn, showTip, type TipLine } from "./hover.ts"
import { colorInk, type Inks, PANEL, WHITE } from "./palette.ts"
import { mix } from "../core/color.ts"
import { brailleBits, brailleGlyph } from "./braille.ts"
import { type BoxTitle, drawBoxFrame } from "./frame.ts"

const GRID_DOTS = 0x333333

export type Series = { name: string; color: number; values: readonly number[]; legend?: string }
export type ChartSpec = {
  series: Series[]
  format: (value: number) => string
  pointLabel: (index: number) => string
  axis: string[]
  ceiling?: number
  extra?: (index: number) => TipLine[]
}

export function niceCeiling(peak: number): number {
  if (peak <= 0) return 1
  const power = 10 ** Math.floor(Math.log10(peak))
  for (const step of [1, 2, 2.5, 5, 10]) if (step * power >= peak) return step * power
  return 10 * power
}

export function resample(values: readonly number[], width: number): number[] {
  if (values.length === 0 || width <= 0) return []
  if (values.length === 1 || width === 1) return Array(width).fill(values[values.length - 1] ?? 0)
  return Array.from({ length: width }, (_, column) => {
    const at = (column * (values.length - 1)) / (width - 1)
    const low = Math.floor(at)
    const share = at - low
    const from = values[low] ?? 0
    return share === 0 ? from : from + ((values[low + 1] ?? from) - from) * share
  })
}

const tickShares = [1, 0.75, 0.5, 0.25]
const pointCount = (spec: ChartSpec) => Math.max(0, ...spec.series.map((series) => series.values.length))

function columnOf(index: number, points: number, plot: Rect): number {
  return plot.x + (points > 1 ? Math.round((index * (plot.columns - 1)) / (points - 1)) : plot.columns - 1)
}

function indexAt(x: number, points: number, plot: Rect): number {
  if (points <= 1) return 0
  return Math.max(0, Math.min(points - 1, Math.round(((x - plot.x) * (points - 1)) / Math.max(1, plot.columns - 1))))
}

function tickRow(plot: Rect, share: number): number {
  return Math.floor(plot.y + plot.rows - share * plot.rows)
}

function drawGrid(frame: Frame, plot: Rect): void {
  const style = colorInk(frame, GRID_DOTS)
  for (const share of tickShares) {
    const y = Math.max(plot.y, tickRow(plot, share))
    for (let x = plot.x; x < plot.x + plot.columns; x += 2) text(frame, x, y, "·", style)
  }
}

function drawAxes(frame: Frame, area: Rect, plot: Rect, ceiling: number, spec: ChartSpec, look: Inks): void {
  const labelled = new Set<number>()
  for (const share of tickShares) {
    const row = tickRow(plot, share)
    const label = spec.format(ceiling * share)
    if (row < plot.y || row >= plot.y + plot.rows || labelled.has(row)) continue
    labelled.add(row)
    text(frame, plot.x - 1 - widthOf(label), row, label, look.faint)
  }
  const axisY = plot.y + plot.rows
  if (axisY >= area.y + area.rows) return
  spec.axis.forEach((label, index) => {
    const share = spec.axis.length > 1 ? index / (spec.axis.length - 1) : 1
    const center = plot.x + Math.round(share * (plot.columns - 1))
    const x = Math.max(plot.x, Math.min(plot.x + plot.columns - widthOf(label), center - Math.floor(widthOf(label) * share)))
    text(frame, x, axisY, label, look.faint)
  })
}

function rowOfValue(plot: Rect, value: number, ceiling: number): number {
  const dots = Math.round((Math.max(0, value) / ceiling) * plot.rows * 4)
  return plot.y + plot.rows - 1 - Math.max(0, Math.ceil(dots / 4) - 1)
}

type Marker = { value: number; color: number }

function drawCrosshair(frame: Frame, plot: Rect, x: number, markers: Marker[], ceiling: number, look: Inks): void {
  const tallest = Math.max(0, ...markers.map((marker) => marker.value))
  const dataTop = tallest > 0 ? rowOfValue(plot, tallest, ceiling) : plot.y + plot.rows
  for (let y = plot.y; y < dataTop; y++) text(frame, x, y, "│", look.faint)
  for (const marker of markers) {
    if (marker.value > 0) text(frame, x, rowOfValue(plot, marker.value, ceiling), "●", colorInk(frame, mix(marker.color, WHITE, 0.4)))
  }
}

/** Dots fade toward the panel near the floor, so a column brightens as it climbs. */
function shade(color: number, row: number, plot: Rect): number {
  const height = (plot.rows - (row - plot.y)) / plot.rows
  return mix(mix(color, PANEL, 0.6), color, height)
}

/** Shorter series draw in front; a cell they share keeps every series' dots in the front series' colour. */
function drawSeries(frame: Frame, plot: Rect, spec: ChartSpec, points: number, ceiling: number): void {
  const peakOf = (series: Series) => Math.max(0, ...series.values)
  const tallestFirst = [...spec.series].sort((a, b) => peakOf(b) - peakOf(a))
  const cells = new Map<number, { bits: number; color: number }>()
  for (const series of tallestFirst) {
    const columns = Math.max(1, Math.round((plot.columns * series.values.length) / points))
    const grid = brailleBits(resample(series.values, columns * 2), ceiling, plot.rows)
    grid.forEach((line, row) => {
      const firstX = plot.x + plot.columns - line.length
      line.forEach((bits, cell) => {
        if (bits === 0) return
        const key = (plot.y + row) * frame.rect.columns + firstX + cell
        cells.set(key, { bits: bits | (cells.get(key)?.bits ?? 0), color: series.color })
      })
    })
  }
  for (const [key, { bits, color }] of cells) {
    const y = Math.floor(key / frame.rect.columns)
    text(frame, key % frame.rect.columns, y, brailleGlyph(bits), colorInk(frame, shade(color, y, plot)))
  }
}

export function plotChart(frame: Frame, area: Rect, spec: ChartSpec, look: Inks): void {
  const points = pointCount(spec)
  const peak = Math.max(0, ...spec.series.flatMap((series) => series.values))
  const ceiling = spec.ceiling ?? niceCeiling(peak)
  const labelWidth = Math.max(...tickShares.map((share) => widthOf(spec.format(ceiling * share)))) + 1
  const plot = { x: area.x + labelWidth, y: area.y, columns: area.columns - labelWidth, rows: area.rows - 1 }
  if (plot.columns < 4 || plot.rows < 1 || points === 0) return
  drawGrid(frame, plot)
  drawSeries(frame, plot, spec, points, ceiling)
  const pointer = pointerIn(frame, { ...plot, rows: plot.rows + 1 })
  const index = pointer ? indexAt(pointer.x, points, plot) : -1
  const shown = spec.series
    .map((series) => ({ series, value: series.values[index - (points - series.values.length)] }))
    .filter((entry): entry is { series: Series; value: number } => entry.value !== undefined)
  if (pointer) {
    const markers = shown.map((entry) => ({ value: entry.value, color: entry.series.color }))
    drawCrosshair(frame, plot, columnOf(index, points, plot), markers, ceiling, look)
  }
  drawAxes(frame, area, plot, ceiling, spec, look)
  if (pointer) {
    showTip({
      title: spec.pointLabel(index),
      lines: [
        ...shown.map((entry) => ({ label: entry.series.name, value: spec.format(entry.value), color: entry.series.color })),
        ...(spec.extra?.(index) ?? []),
      ],
    })
  }
}

export function drawLegend(frame: Frame, rect: Rect, titleEnd: number, series: Series[], look: Inks): void {
  const width = series.reduce((sum, entry) => sum + widthOf(entry.legend ?? entry.name) + 4, 0) + 1
  let x = rect.x + rect.columns - 2 - width
  if (x < titleEnd + 1) return
  for (const entry of series) {
    x = text(frame, x, rect.y, "  ", look.muted)
    x = text(frame, x, rect.y, "●", colorInk(frame, entry.color))
    x = text(frame, x, rect.y, ` ${entry.legend ?? entry.name}`, look.muted)
  }
  text(frame, x, rect.y, " ", look.muted)
}

export function drawChart(frame: Frame, rect: Rect, title: BoxTitle, spec: ChartSpec, look: Inks): void {
  const inner = drawBoxFrame(frame, rect, title, look)
  drawLegend(frame, rect, inner.titleEnd, spec.series, look)
  plotChart(frame, { ...inner, y: inner.y + 1, rows: inner.rows - 1 }, spec, look)
}
