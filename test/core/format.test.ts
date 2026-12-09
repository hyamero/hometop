import assert from "node:assert/strict"
import { test } from "node:test"
import { compactTokens, meterTone, money } from "../../src/core/format.ts"

test("compactTokens", () => {
  assert.equal(compactTokens(999), "999")
  assert.equal(compactTokens(1234), "1.2K")
  assert.equal(compactTokens(1_200_000), "1.2M")
  assert.equal(compactTokens(18_400_000), "18.4M")
  assert.equal(compactTokens(2_100_000_000), "2.1B")
})

test("money", () => {
  assert.equal(money(3.4, false), "$3.40")
  assert.equal(money(412.3, false), "$412")
  assert.equal(money(12_345, false), "$12.3K")
  assert.equal(money(3.4, true), "$3.40+?")
  assert.equal(money(0, true), "$?")
})

test("meterTone", () => {
  assert.equal(meterTone(69.9), "ok")
  assert.equal(meterTone(70), "warn")
  assert.equal(meterTone(90), "warn")
  assert.equal(meterTone(90.1), "danger")
})
