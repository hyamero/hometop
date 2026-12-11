import assert from "node:assert/strict"
import { test } from "node:test"
import { ageText, compactBytes, compactTokens, meterTone, money, uptimeText } from "../../src/core/format.ts"

test("compactTokens", () => {
  assert.equal(compactTokens(999), "999")
  assert.equal(compactTokens(1234), "1.2K")
  assert.equal(compactTokens(360_000), "360K")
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

test("compactBytes", () => {
  assert.equal(compactBytes(500), "500B")
  assert.equal(compactBytes(80 * 1024), "80K")
  assert.equal(compactBytes(1.2 * 1024 * 1024), "1.2M")
  assert.equal(compactBytes(14.2 * 1024 ** 3), "14G")
  assert.equal(compactBytes(1.5 * 1024 ** 4), "1.5T")
})

test("ageText", () => {
  assert.equal(ageText(30_000), "just now")
  assert.equal(ageText(17 * 60_000), "17m ago")
  assert.equal(ageText(3 * 3_600_000), "3h ago")
  assert.equal(ageText(50 * 3_600_000), "2d ago")
})

test("uptimeText shows the two largest units", () => {
  assert.equal(uptimeText(7 * 86_400 + 4 * 3_600 + 59 * 60), "7d 4h")
  assert.equal(uptimeText(3 * 3_600 + 5 * 60), "3h 5m")
  assert.equal(uptimeText(42 * 60 + 10), "42m")
})
