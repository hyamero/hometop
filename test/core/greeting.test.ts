import assert from "node:assert/strict"
import { test } from "node:test"
import { displayName, greeting, greetings, periodOf } from "../../src/core/greeting.ts"

const at = (hour: number) => new Date(2026, 11, 9, hour, 30).getTime()

test("the time of day picks the period", () => {
  assert.equal(periodOf(at(4)), "night")
  assert.equal(periodOf(at(5)), "morning")
  assert.equal(periodOf(at(11)), "morning")
  assert.equal(periodOf(at(12)), "afternoon")
  assert.equal(periodOf(at(17)), "afternoon")
  assert.equal(periodOf(at(18)), "evening")
  assert.equal(periodOf(at(22)), "evening")
  assert.equal(periodOf(at(23)), "night")
})

const spelled = (period: keyof typeof greetings, name: string, weekday: string) =>
  greetings[period].map((phrase) => phrase.replace("{weekday}", weekday).replace("{name}", name))

test("the greeting is a phrase for its period with the name in it", () => {
  assert.ok(spelled("evening", "octo", "wednesday").includes(greeting(at(19), "octo")))
  assert.ok(spelled("morning", "octo", "wednesday").includes(greeting(at(8), "octo")))
  assert.ok(spelled("night", "octo", "wednesday").includes(greeting(at(2), "octo")))
})

test("the greeting holds within a period and changes across days", () => {
  assert.equal(greeting(at(18), "octo"), greeting(at(22), "octo"))
  const week = Array.from({ length: 14 }, (_, day) => greeting(new Date(2026, 11, day + 1, 19).getTime(), "octo"))
  assert.ok(new Set(week).size > 2)
})

test("displayName prefers the override, then the github login, then the account", () => {
  assert.equal(displayName({ override: "Dale", account: "hyamero-mac" }, "hyamero"), "Dale")
  assert.equal(displayName({ override: "  ", account: "hyamero-mac" }, "hyamero"), "hyamero")
  assert.equal(displayName({ override: null, account: "hyamero-mac" }, null), "hyamero-mac")
  assert.equal(displayName({ override: null, account: "" }, null), null)
})
