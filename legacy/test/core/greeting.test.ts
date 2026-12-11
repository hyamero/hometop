import assert from "node:assert/strict"
import { test } from "node:test"
import { displayName, greeting, periodOf, phrasesFor } from "../../src/core/greeting.ts"

const at = (hour: number) => new Date(2026, 11, 9, hour, 30).getTime()

test("the time of day picks the period", () => {
  assert.equal(periodOf(at(4)), "late")
  assert.equal(periodOf(at(5)), "early")
  assert.equal(periodOf(at(8)), "morning")
  assert.equal(periodOf(at(12)), "afternoon")
  assert.equal(periodOf(at(18)), "evening")
  assert.equal(periodOf(at(23)), "late")
})

const wednesday = (hour: number) => new Date(2026, 11, 9, hour, 30).getTime()
const friday = (hour: number) => new Date(2026, 11, 11, hour, 30).getTime()

test("the greeting is one of its period's phrases with the name in it", () => {
  for (const hour of [2, 6, 9, 14, 19]) {
    const options = phrasesFor(wednesday(hour)).map((phrase) => phrase.replace("{name}", "octo"))
    assert.ok(options.includes(greeting(wednesday(hour), "octo")), String(hour))
  }
})

test("only fridays and weekends are named, and never late at night", () => {
  assert.ok(!phrasesFor(wednesday(19)).some((phrase) => phrase.includes("wednesday")))
  assert.ok(phrasesFor(friday(19)).includes("happy friday, {name}"))
  assert.ok(!phrasesFor(friday(23)).some((phrase) => phrase.includes("friday")))
})

test("the greeting holds within a period and changes across days", () => {
  assert.equal(greeting(at(18), "octo"), greeting(at(22), "octo"))
  const fortnight = Array.from({ length: 14 }, (_, day) => greeting(new Date(2026, 11, day + 1, 19).getTime(), "octo"))
  assert.ok(new Set(fortnight).size > 1)
})

test("displayName prefers the override, then the github login, then the account", () => {
  assert.equal(displayName({ override: "Dale", account: "hyamero-mac" }, "hyamero"), "Dale")
  assert.equal(displayName({ override: "  ", account: "hyamero-mac" }, "hyamero"), "hyamero")
  assert.equal(displayName({ override: null, account: "hyamero-mac" }, null), "hyamero-mac")
  assert.equal(displayName({ override: null, account: "" }, null), null)
})
