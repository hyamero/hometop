import assert from "node:assert/strict"
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { calendarStats, fetchCalendar, loadCalendarCache, parseCalendar, saveCalendarCache } from "../../src/collectors/github.ts"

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

function fakeCommand(script: string): string {
  const dir = mkdtempSync(join(tmpdir(), "hometop-gh-"))
  const path = join(dir, "gh")
  writeFileSync(path, `#!/bin/sh\n${script}\n`, { mode: 0o755 })
  return path
}

test("a signed-out gh says how to sign in", async () => {
  const gh = fakeCommand('echo "To get started with GitHub CLI, please run:  gh auth login" >&2\nexit 4')
  await assert.rejects(fetchCalendar(gh), { message: "gh not signed in (run gh auth login)" })
})

test("a missing gh says it is not installed", async () => {
  await assert.rejects(fetchCalendar("/nonexistent/gh"), { message: "gh not installed" })
})

test("other gh failures show the first line of stderr", async () => {
  const gh = fakeCommand('echo "HTTP 502: Bad Gateway" >&2\necho "second line" >&2\nexit 1')
  await assert.rejects(fetchCalendar(gh), { message: "HTTP 502: Bad Gateway" })
})
