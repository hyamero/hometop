import assert from "node:assert/strict"
import { test } from "node:test"
import { boxIds, tabs } from "../../src/tabs.ts"
import { type BoxSize, layoutBoxes } from "../../src/view/boxes.ts"

const area = { x: 0, y: 0, columns: 100, rows: 30 }
const overview = tabs[0]
const system = tabs[1]
if (!overview || !system) throw new Error("missing tabs")

const overviewSizes: Record<string, BoxSize> = {
  mac: { minRows: 5, minColumns: 30, rows: 7 },
  ai: { minRows: 4, minColumns: 30, rows: "grow", weight: 3 },
  tokens: { minRows: 6, minColumns: 20, rows: "grow", weight: 2 },
  github: { minRows: 9, minColumns: 30, rows: 9 },
}

const rectOf = (result: ReturnType<typeof layoutBoxes>, id: string) => result.placed.find((entry) => entry.id === id)?.rect

test("boxIds lists a tab's boxes in number order", () => {
  assert.deepEqual(boxIds(1), ["cpu", "mem", "net", "disks", "proc", "wallpaper"])
})

test("a hidden box gives its width to the box beside it", () => {
  const result = layoutBoxes(area, overview.rows, overview.drop, new Set(["tokens"]), (id) => overviewSizes[id] as BoxSize)
  assert.equal(rectOf(result, "tokens"), undefined)
  assert.equal(rectOf(result, "ai")?.columns, 100)
  assert.deepEqual(result.dropped, [])
})

test("visible boxes share a row by weight with a one-column gap", () => {
  const result = layoutBoxes(area, overview.rows, overview.drop, new Set(), (id) => overviewSizes[id] as BoxSize)
  const ai = rectOf(result, "ai")
  const tokens = rectOf(result, "tokens")
  assert.equal(ai?.columns, 59)
  assert.equal(tokens?.x, 60)
  assert.equal(tokens?.columns, 40)
})

test("hiding a whole row hands its height to the growing row", () => {
  const sizes: Record<string, BoxSize> = {
    cpu: { minRows: 5, minColumns: 20, rows: 8 },
    mem: { minRows: 6, minColumns: 20, rows: 9 },
    net: { minRows: 6, minColumns: 20, rows: 9 },
    disks: { minRows: 4, minColumns: 20, rows: "grow", weight: 2 },
    proc: { minRows: 6, minColumns: 20, rows: "grow", weight: 3 },
  }
  const all = layoutBoxes(area, system.rows, system.drop, new Set(), (id) => sizes[id] as BoxSize)
  const hidden = layoutBoxes(area, system.rows, system.drop, new Set(["mem", "net"]), (id) => sizes[id] as BoxSize)
  assert.equal(rectOf(all, "proc")?.rows, 13)
  assert.equal(rectOf(hidden, "proc")?.rows, 22)
  assert.equal(rectOf(hidden, "proc")?.y, 8)
})

test("boxes that don't fit step aside in the tab's drop order", () => {
  const small = { ...area, rows: 22 }
  const sizes: Record<string, BoxSize> = { ...overviewSizes, ai: { minRows: 10, minColumns: 30, rows: "grow", weight: 3 } }
  const result = layoutBoxes(small, overview.rows, overview.drop, new Set(), (id) => sizes[id] as BoxSize)
  assert.deepEqual(result.dropped, ["github"])
  assert.equal(rectOf(result, "github"), undefined)
  const used = result.placed.reduce((bottom, entry) => Math.max(bottom, entry.rect.y + entry.rect.rows), 0)
  assert.equal(used, 22)
})

test("the first box always renders, clamped to the area", () => {
  const tiny = { ...area, rows: 3 }
  const result = layoutBoxes(tiny, overview.rows, overview.drop, new Set(), (id) => overviewSizes[id] as BoxSize)
  assert.deepEqual(result.dropped, ["github", "tokens", "ai"])
  assert.deepEqual(rectOf(result, "mac"), { x: 0, y: 0, columns: 100, rows: 3 })
})

test("a box too narrow for its row steps aside", () => {
  const narrow = { ...area, columns: 45 }
  const result = layoutBoxes(narrow, overview.rows, overview.drop, new Set(), (id) => overviewSizes[id] as BoxSize)
  assert.deepEqual(result.dropped, ["tokens"])
  assert.equal(rectOf(result, "ai")?.columns, 45)
})

test("growing boxes stop at their max rows and the rows left over stay empty", () => {
  const sizes: Record<string, BoxSize> = {
    mac: { minRows: 5, minColumns: 30, rows: "grow", maxRows: 9 },
    ai: { minRows: 4, minColumns: 30, rows: 6, weight: 3 },
    tokens: { minRows: 6, minColumns: 20, rows: "grow", maxRows: 14, weight: 2 },
    github: { minRows: 9, minColumns: 30, rows: 9 },
  }
  const result = layoutBoxes({ ...area, rows: 40 }, overview.rows, overview.drop, new Set(), (id) => sizes[id] as BoxSize)
  assert.equal(rectOf(result, "mac")?.rows, 9)
  assert.equal(rectOf(result, "tokens")?.rows, 14)
  assert.equal(rectOf(result, "github")?.rows, 9)
  assert.equal(rectOf(result, "github")?.y, area.y + 9 + 14)
})

const fixed = (rows: number): BoxSize => ({ minRows: rows, minColumns: 10, rows })
const pair = { a: fixed(5), b: fixed(3) } as Record<string, BoxSize>
const tall = { x: 0, y: 0, columns: 40, rows: 20 }

test("leftover rows become a filler above the named box", () => {
  const result = layoutBoxes(tall, [["a"], ["b"]], [], new Set(), (id) => pair[id] as BoxSize, { before: "b", minRows: 5 })
  assert.deepEqual(result.filler, { x: 0, y: 5, columns: 40, rows: 12 })
  assert.equal(rectOf(result, "b")?.y, 17)
})

test("too few leftover rows leave no filler", () => {
  const short = { ...tall, rows: 12 }
  const result = layoutBoxes(short, [["a"], ["b"]], [], new Set(), (id) => pair[id] as BoxSize, { before: "b", minRows: 5 })
  assert.equal(result.filler, null)
  assert.equal(rectOf(result, "b")?.y, 5)
})

test("a filler before a hidden box goes to the end", () => {
  const result = layoutBoxes(tall, [["a"], ["b"]], [], new Set(["b"]), (id) => pair[id] as BoxSize, { before: "b", minRows: 5 })
  assert.deepEqual(result.filler, { x: 0, y: 5, columns: 40, rows: 15 })
})
