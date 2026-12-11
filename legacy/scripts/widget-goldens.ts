/**
 * Records what 0.1.0's charts, braille strips and widgets draw, for the Rust port's `charts.json` and `widgets.json`.
 * `node scripts/widget-goldens.ts <outDir>`; run with TZ=UTC.
 */
import { mkdirSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { createTestApp } from "tui"
import { drawBraille } from "../src/view/braille.ts"
import { drawChart, plotChart } from "../src/view/chart.ts"
import { beginHover, drawTip, isPointerMove } from "../src/view/hover.ts"
import { type Inks, inksFor } from "../src/view/palette.ts"
import {
  cardRows,
  cardTitle,
  contributionGrid,
  dotMeter,
  limitsFor,
  meterRow,
  tempColor,
  thinBar,
  toolLine,
  toolSection,
  usageText,
} from "../src/view/widgets.ts"
import { fixtureState } from "../test/view/fixture-state.ts"

if (process.env.TZ !== "UTC") throw new Error("run with TZ=UTC")
const outDir = process.argv[2]
if (!outDir) throw new Error("usage: node scripts/widget-goldens.ts <outDir>")

type Frame = Parameters<NonNullable<Parameters<typeof createTestApp>[0]["view"]>>[0]
type Scene = { text: string[]; cells: [number, number, string, string, string, number][] }

function record(columns: number, rows: number, draw: (frame: Frame, look: Inks) => void, pointer?: [number, number]): Scene {
  const app = createTestApp({
    columns,
    rows,
    mouse: true,
    keys: isPointerMove,
    view: (frame) => {
      beginHover()
      draw(frame, inksFor(frame))
      drawTip(frame, inksFor(frame))
    },
  })
  if (pointer) app.input(`\x1b[<35;${pointer[0] + 1};${pointer[1] + 1}M`)
  const text = app.screen()
  const cells: Scene["cells"] = []
  for (let y = 0; y < rows; y++) {
    for (let x = 0; x < columns; x++) {
      const cell = app.cell(x, y)
      const char = Array.from(text[y] ?? "")[x] ?? " "
      if (char !== " ") cells.push([x, y, char, String(cell.fg), String(cell.bg), cell.bold ? 1 : 0])
    }
  }
  return { text, cells }
}

const single = {
  series: [{ name: "a", color: 0x52a8ff, values: Array(20).fill(50) }],
  ceiling: 100,
  format: (value: number) => `${value}`,
  pointLabel: (index: number) => `pt ${index}`,
  axis: ["old", "new"],
}
const double = {
  series: [
    { name: "Claude", color: 0xffb224, values: [1, 5, 3, 8, 2, 9, 4, 6, 7, 3] },
    { name: "Codex", color: 0x52a8ff, values: [0, 2, 1, 1, 4, 3], legend: "Codex" },
  ],
  format: (value: number) => `${value.toFixed(0)}M`,
  pointLabel: (index: number) => `day ${index}`,
  axis: ["a", "b", "c"],
  extra: (index: number) => [{ label: "total", value: `${index}`, color: undefined }],
}

const charts = {
  one: record(30, 9, (frame, look) => plotChart(frame, frame.rect, single, look)),
  one_hover: record(30, 9, (frame, look) => plotChart(frame, frame.rect, single, look), [10, 5]),
  two: record(44, 12, (frame, look) => plotChart(frame, frame.rect, double, look)),
  two_hover: record(44, 12, (frame, look) => plotChart(frame, frame.rect, double, look), [30, 6]),
  chart: record(40, 12, (frame, look) => drawChart(frame, frame.rect, { number: 2, name: "tokens · per day" }, double, look)),
  chart_wide: record(70, 12, (frame, look) => drawChart(frame, frame.rect, { name: "tok" }, double, look)),
  braille: record(6, 3, (frame) => drawBraille(frame, frame.rect, [1, 2, 3, 9, 12, 5, 7], { ceiling: 12 })),
}

const state = fixtureState()
const calendar = state.github.calendar
if (!calendar) throw new Error("the fixture has no calendar")
const window = (label: string, usedPercent: number, resetsAt: number | null) => ({ id: "x", label, usedPercent, resetsAt })
const meters = [
  window("5h", 42, state.now + 5_400_000),
  window("week", 95, state.now + 3 * 86_400_000),
  window("week Sonnet", 12.5, state.now - 1),
  window("5h", 70, null),
]
const tools = ["claude", "codex", "opencode", "gemini", "copilot"] as const
const shares = (values: number[], draw: (frame: Frame, row: number, share: number, look: Inks) => void) => (frame: Frame, look: Inks) =>
  values.forEach((share, row) => draw(frame, row, share, look))
const grid = (area: { x: number; y: number; columns: number; rows: number }) => (frame: Frame, look: Inks) => contributionGrid(frame, area, calendar, look)

const indexing = fixtureState()
indexing.usage = null
indexing.indexing = { done: 3, total: 7 }
indexing.limits = {}
const rowText = (row: ReturnType<typeof cardRows>[number]) => (row.kind === "window" ? row.window.label : row.kind === "usage" ? row.label : row.text)

const widgets = {
  dots: record(24, 3, shares([0, 0.37, 1], (frame, row, share, look) => dotMeter(frame, { x: 2, y: row, columns: 20, rows: 1 }, share, look))),
  thin: record(24, 4, shares([0, 0.5, 0.55, 1], (frame, row, share, look) => thinBar(frame, { x: 2, y: row, columns: 10, rows: 1 }, share, look.green, look.track))),
  meters: record(50, 4, (frame, look) => meters.forEach((meter, row) => meterRow(frame, { x: 1, y: row, columns: 46, rows: 1 }, meter, state.now, look))),
  meters_narrow: record(30, 1, (frame, look) => meterRow(frame, { x: 0, y: 0, columns: 30, rows: 1 }, meters[1] ?? window("", 0, null), state.now, look, 4)),
  sections: record(50, 18, (frame, look) => tools.forEach((tool, row) => toolSection(frame, { x: 1, y: row * 3, columns: 46, rows: 3 }, tool, state, look))),
  lines: record(80, 5, (frame, look) => tools.forEach((tool, row) => toolLine(frame, { x: 1, y: row, columns: 78, rows: 1 }, tool, state, look))),
  lines_clip: record(30, 2, (frame, look) => toolLine(frame, { x: 1, y: 0, columns: 20, rows: 1 }, "claude", state, look)),
  grid: record(40, 9, grid({ x: 2, y: 1, columns: 30, rows: 7 })),
  grid_hover: record(40, 9, grid({ x: 2, y: 1, columns: 30, rows: 7 }), [29, 3]),
  grid_narrow: record(20, 9, grid({ x: 0, y: 0, columns: 11, rows: 3 })),
  temps: [10, 40, 55, 70, 80, 90, 100, Number.NaN].map(tempColor),
  cardTitles: tools.map((tool) => cardTitle(tool, limitsFor(tool, state))),
  usage: usageText({ input: 0, output: 0, cacheWrite: 0, cacheRead: 0, reasoning: 0, tokens: 1234567, cost: 12.345, unpriced: false }),
  cardRows: tools.map((tool) => cardRows(tool, state).map(rowText)),
  cardRowsIndexing: tools.map((tool) => cardRows(tool, indexing).map(rowText)),
  layouts: {
    grid: { leading: 0, weekCount: 53, shown: 15, width: 29 },
    narrow: { leading: 0, weekCount: 53, shown: 5, width: 9 },
  },
}

mkdirSync(outDir, { recursive: true })
writeFileSync(join(outDir, "charts.json"), JSON.stringify(charts))
writeFileSync(join(outDir, "widgets.json"), JSON.stringify(widgets))
