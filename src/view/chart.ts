import { type Frame, type Rect, text, widthOf } from "tui"
import { pointerIn, showTip, type TipLine } from "./hover.ts"
import { colorInk, GRID, type Inks, MUTED, PANEL, WHITE } from "./palette.ts"
import { block, curve, fillCells, flush, mix } from "./pixels.ts"
import { drawPanel } from "./widgets.ts"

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

function drawGrid(plot: Rect): void {
  const bottom = (plot.y + plot.rows) * 2
  const height = plot.rows * 2
  for (const share of tickShares) {
    const y = Math.min(bottom - 1, Math.round(bottom - share * height))
    for (let x = plot.x; x < plot.x + plot.columns; x += 2) block(x, y, x + 1, y + 1, GRID)
  }
}

function drawAxes(frame: Frame, area: Rect, plot: Rect, ceiling: number, spec: ChartSpec, look: Inks): void {
  const bottom = (plot.y + plot.rows) * 2
  const labelled = new Set<number>()
  for (const share of tickShares) {
    const row = Math.floor((bottom - share * plot.rows * 2) / 2)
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

function drawCrosshair(plot: Rect, x: number, markers: { value: number; color: number }[], ceiling: number): void {
  const top = plot.y * 2
  const bottom = (plot.y + plot.rows) * 2
  block(x, top, x + 1, bottom, mix(MUTED, PANEL, 0.55))
  for (const marker of markers) {
    const y = Math.max(top, Math.min(bottom - 1, Math.round(bottom - (marker.value / ceiling) * (bottom - top))))
    block(x, y, x + 1, y + 1, mix(marker.color, WHITE, 0.5))
  }
}

export function plotChart(frame: Frame, area: Rect, spec: ChartSpec, look: Inks): void {
  const points = pointCount(spec)
  const peak = Math.max(0, ...spec.series.flatMap((series) => series.values))
  const ceiling = spec.ceiling ?? niceCeiling(peak)
  const labelWidth = Math.max(...tickShares.map((share) => widthOf(spec.format(ceiling * share)))) + 1
  const plot = { x: area.x + labelWidth, y: area.y, columns: area.columns - labelWidth, rows: area.rows - 1 }
  if (plot.columns < 4 || plot.rows < 1 || points === 0) return
  fillCells(plot, PANEL)
  drawGrid(plot)
  for (const series of spec.series) {
    const columns = Math.max(1, Math.round((plot.columns * series.values.length) / points))
    curve(plot, resample(series.values, columns), ceiling, series.color)
  }
  const pointer = pointerIn(frame, { ...plot, rows: plot.rows + 1 })
  const index = pointer ? indexAt(pointer.x, points, plot) : -1
  const shown = spec.series
    .map((series) => ({ series, value: series.values[index - (points - series.values.length)] }))
    .filter((entry): entry is { series: Series; value: number } => entry.value !== undefined)
  if (pointer) {
    const markers = shown.map((entry) => ({ value: entry.value, color: entry.series.color }))
    drawCrosshair(plot, columnOf(index, points, plot), markers, ceiling)
  }
  flush(frame, plot)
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

function drawLegend(frame: Frame, rect: Rect, title: string, series: Series[], look: Inks): void {
  const width = series.reduce((sum, entry) => sum + widthOf(entry.legend ?? entry.name) + 4, 0) + 1
  let x = rect.x + rect.columns - 2 - width
  if (x < rect.x + widthOf(title) + 5) return
  for (const entry of series) {
    x = text(frame, x, rect.y, "  ", look.muted)
    x = text(frame, x, rect.y, "●", colorInk(frame, entry.color))
    x = text(frame, x, rect.y, ` ${entry.legend ?? entry.name}`, look.muted)
  }
  text(frame, x, rect.y, " ", look.muted)
}

export function drawChart(frame: Frame, rect: Rect, title: string, spec: ChartSpec, look: Inks): void {
  const inner = drawPanel(frame, rect, title, look)
  if (spec.series.length > 1 || spec.series[0]?.name !== title) drawLegend(frame, rect, title, spec.series, look)
  plotChart(frame, { ...inner, y: inner.y + 1, rows: inner.rows - 1 }, spec, look)
}
