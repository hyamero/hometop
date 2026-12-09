import assert from "node:assert/strict"
import { test } from "node:test"
import { displayName, greeting } from "../../src/core/greeting.ts"

const at = (hour: number) => new Date(2026, 11, 9, hour, 30).getTime()

test("greeting follows the time of day", () => {
  assert.equal(greeting(at(4)), "good night")
  assert.equal(greeting(at(5)), "good morning")
  assert.equal(greeting(at(11)), "good morning")
  assert.equal(greeting(at(12)), "good afternoon")
  assert.equal(greeting(at(17)), "good afternoon")
  assert.equal(greeting(at(18)), "good evening")
  assert.equal(greeting(at(22)), "good evening")
  assert.equal(greeting(at(23)), "good night")
})

test("displayName prefers the override, then the github login, then the account", () => {
  assert.equal(displayName({ override: "Dale", account: "hyamero-mac" }, "hyamero"), "Dale")
  assert.equal(displayName({ override: "  ", account: "hyamero-mac" }, "hyamero"), "hyamero")
  assert.equal(displayName({ override: null, account: "hyamero-mac" }, null), "hyamero-mac")
  assert.equal(displayName({ override: null, account: "" }, null), null)
})
