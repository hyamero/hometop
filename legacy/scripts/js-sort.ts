// Usage: node scripts/js-sort.ts ../tests/golden
// Records what V8's Array.prototype.sort does with NaN and infinite keys, for core::jssort.
import { writeFileSync } from "node:fs"
import { join } from "node:path"

const outDir = process.argv[2]
if (!outDir) throw new Error("usage: node scripts/js-sort.ts <golden dir>")

function mulberry32(seed: number) {
  let a = seed
  return () => {
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const random = mulberry32(20261211)
const pick = <T>(items: T[]): T => items[Math.floor(random() * items.length)] as T
const special = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]

const shapes: Record<string, (length: number) => number[]> = {
  small: (length) => Array.from({ length }, () => Math.floor(random() * 10)),
  wide: (length) => Array.from({ length }, () => Math.floor(random() * 2000) - 1000 + random()),
  special: (length) => Array.from({ length }, () => (random() < 0.15 ? pick(special) : Math.floor(random() * 6))),
  runs: (length) => {
    const values: number[] = []
    while (values.length < length) {
      const count = 1 + Math.floor(random() * 40)
      const start = Math.floor(random() * 50)
      const step = pick([-2, -1, 0, 1, 1, 2])
      for (let index = 0; index < count; index++) values.push(start + step * index + (random() < 0.03 ? pick(special) : 0))
    }
    return values.slice(0, length)
  },
}

const comparators: Record<string, (a: number, b: number) => number> = {
  desc: (a, b) => b - a,
  asc: (a, b) => a - b,
  sign: (a, b) => (a < b ? -1 : a > b ? 1 : 0),
}

const lengths = [...Array.from({ length: 81 }, (_, index) => index), 100, 127, 128, 129, 200, 257, 500, 1000, 3000]
const cases = []
for (const length of lengths) {
  for (const [shape, make] of Object.entries(shapes)) {
    for (const [name, compare] of Object.entries(comparators)) {
      const values = make(length)
      const indexed = values.map((value, index) => ({ value, index }))
      indexed.sort((a, b) => compare(a.value, b.value))
      const text = (value: number) => (Number.isNaN(value) ? "NaN" : Number.isFinite(value) ? value : value > 0 ? "Infinity" : "-Infinity")
      cases.push({ shape, compare: name, values: values.map(text), order: indexed.map((entry) => entry.index) })
    }
  }
}
writeFileSync(join(outDir, "js-sort.json"), `${JSON.stringify({ node: process.version, cases })}\n`)
