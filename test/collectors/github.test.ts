import assert from "node:assert/strict"
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { calendarStats, loadCalendarCache, parseCalendar, saveCalendarCache } from "../../src/collectors/github.ts"

const body = JSON.parse(readFileSync(new URL("../fixtures/github/calendar.json", import.meta.url), "utf8"))

test("parseCalendar flattens weeks and maps levels", () => {
  const calendar = parseCalendar(body)
  assert.equal(calendar.login, "octo")
  assert.equal(calendar.total, 31)
  assert.equal(calendar.days.length, 14)
  assert.deepEqual(calendar.days[0], { date: "2026-11-29", count: 0, level: 0 })
  assert.deepEqual(calendar.days[11], { date: "2026-12-10", count: 9, level: 4 })
  assert.throws(() => parseCalendar({ errors: [{ message: "bad" }] }))
})

test("calendarStats counts streaks and the busiest day", () => {
  const calendar = parseCalendar(body)
  assert.deepEqual(calendarStats(calendar, "2026-12-09"), { current: 3, longest: 3, busiest: { date: "2026-12-10", count: 9 } })
  assert.equal(calendarStats(calendar, "2026-12-11").current, 2)
  assert.equal(calendarStats(calendar, "2026-12-12").current, 2)
  const quiet = { ...calendar, days: calendar.days.map((day) => ({ ...day, count: 0, level: 0 as const })) }
  assert.deepEqual(calendarStats(quiet, "2026-12-09"), { current: 0, longest: 0, busiest: null })
})

test("the calendar cache round-trips and ignores corrupt files", () => {
  const dir = join(mkdtempSync(join(tmpdir(), "hometop-gh-")), "cache")
  const value = { at: 123, calendar: parseCalendar(body) }
  saveCalendarCache(dir, value)
  assert.deepEqual(loadCalendarCache(dir), value)
  writeFileSync(join(dir, "github-v1.json"), "{oops")
  assert.equal(loadCalendarCache(dir), null)
  assert.equal(loadCalendarCache(join(dir, "missing")), null)
})
