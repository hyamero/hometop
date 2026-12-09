import { type Rect, split } from "tui"

export type BoxSize = { minRows: number; minColumns: number; rows: number | "grow"; weight?: number }
export type Placed = { id: string; rect: Rect }
type Sizer = (id: string, columns: number) => BoxSize

const gap = 1

function rowWidths(area: Rect, row: string[], sizer: Sizer): { id: string; x: number; columns: number }[] {
  const weights = row.map((id) => -(sizer(id, area.columns).weight ?? 1))
  return split({ ...area, rows: 1 }, "columns", weights, gap).map((rect, index) => ({ id: row[index] ?? "", x: rect.x, columns: rect.columns }))
}

type RowPlan = { boxes: { id: string; x: number; columns: number; size: BoxSize }[]; minRows: number; rows: number | "grow" }

function planRow(area: Rect, row: string[], sizer: Sizer): RowPlan {
  const boxes = rowWidths(area, row, sizer).map((box) => ({ ...box, size: sizer(box.id, box.columns) }))
  const minRows = Math.max(...boxes.map((box) => box.size.minRows))
  const grows = boxes.some((box) => box.size.rows === "grow")
  const fixed = Math.max(minRows, ...boxes.map((box) => (typeof box.size.rows === "number" ? box.size.rows : 0)))
  return { boxes, minRows, rows: grows ? "grow" : fixed }
}

function tooNarrow(area: Rect, row: string[], sizer: Sizer): boolean {
  const needed = row.reduce((sum, id) => sum + sizer(id, area.columns).minColumns, 0) + gap * (row.length - 1)
  return needed > area.columns
}

function heightsFor(plans: RowPlan[], available: number): number[] {
  const heights = plans.map((plan) => (plan.rows === "grow" ? plan.minRows : plan.rows))
  let spare = available - heights.reduce((sum, rows) => sum + rows, 0)
  for (let index = plans.length - 1; index >= 0 && spare < 0; index--) {
    const plan = plans[index]
    if (!plan || plan.rows === "grow") continue
    const give = Math.min(-spare, (heights[index] ?? 0) - plan.minRows)
    heights[index] = (heights[index] ?? 0) - give
    spare += give
  }
  if (spare <= 0) return heights
  const growing = plans.flatMap((plan, index) => (plan.rows === "grow" ? [index] : []))
  const receivers = growing.length > 0 ? growing : [plans.length - 1]
  receivers.forEach((index, order) => {
    const share = Math.floor(spare / receivers.length) + (order === receivers.length - 1 ? spare % receivers.length : 0)
    heights[index] = (heights[index] ?? 0) + share
  })
  return heights
}

export function layoutBoxes(
  area: Rect,
  rows: readonly (readonly string[])[],
  drop: readonly string[],
  hidden: ReadonlySet<string>,
  sizer: Sizer,
): { placed: Placed[]; dropped: string[] } {
  const dropped: string[] = []
  const visibleRows = () => rows.map((row) => row.filter((id) => !hidden.has(id) && !dropped.includes(id))).filter((row) => row.length > 0)
  const nextDrop = (among: readonly string[]) => drop.find((id) => among.includes(id) && !dropped.includes(id))
  for (;;) {
    const current = visibleRows()
    const narrowRow = current.find((row) => tooNarrow(area, row, sizer))
    const minTotal = current.reduce((sum, row) => sum + planRow(area, row, sizer).minRows, 0)
    const candidate = narrowRow ? nextDrop(narrowRow) : minTotal > area.rows ? nextDrop(current.flat()) : undefined
    if (!candidate) break
    dropped.push(candidate)
  }
  const plans = visibleRows().map((row) => planRow(area, row, sizer))
  const heights = heightsFor(plans, area.rows)
  const placed: Placed[] = []
  let y = area.y
  plans.forEach((plan, index) => {
    const rowsLeft = area.y + area.rows - y
    const height = Math.min(heights[index] ?? 0, rowsLeft)
    if (height <= 0) return
    for (const box of plan.boxes) placed.push({ id: box.id, rect: { x: box.x, y, columns: box.columns, rows: height } })
    y += height
  })
  return { placed, dropped }
}
