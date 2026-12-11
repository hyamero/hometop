import assert from "node:assert/strict"
import { test } from "node:test"
import { dayOffset, formatDay, formatReset, localDay } from "../../src/core/time.ts"

test("formatReset", () => {
  const now = new Date(2026, 11, 9, 18, 42).getTime()
  assert.equal(formatReset(now, now - 1000), "now")
  assert.equal(formatReset(now, now + 13 * 60_000), "13m")
  assert.equal(formatReset(now, now + (2 * 60 + 13) * 60_000), "2h13m")
  assert.equal(formatReset(now, now + (2 * 60 + 5) * 60_000), "2h05m")
  assert.equal(formatReset(now, new Date(2026, 11, 11, 1, 0).getTime()), "Fri")
  assert.equal(formatReset(now, new Date(2027, 0, 1).getTime()), "1 Jan")
  assert.equal(formatReset(now, null), "")
})

test("localDay rolls over at local midnight", () => {
  assert.equal(localDay(new Date(2026, 11, 9, 23, 59).getTime()), "2026-12-09")
  assert.equal(localDay(new Date(2026, 11, 10, 0, 0).getTime()), "2026-12-10")
  assert.equal(dayOffset("2026-12-09", -6), "2026-12-03")
  assert.equal(dayOffset("2026-03-01", -1), "2026-02-28")
})

test("formatDay", () => {
  assert.equal(formatDay("2025-12-27"), "27 Dec 2025")
})
