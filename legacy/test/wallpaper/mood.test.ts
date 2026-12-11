import assert from "node:assert/strict"
import { test } from "node:test"
import { clockLight, easeMood, targetMood } from "../../src/wallpaper/mood.ts"

const at = (hour: number) => new Date(2026, 11, 9, hour, 0)

test("the clock gives full light at noon and none at 2am", () => {
  assert.equal(clockLight(13).daylight, 1)
  assert.equal(clockLight(2).daylight, 0)
  assert.equal(clockLight(13).warmth, 0)
})

test("dawn and dusk sit between, warmest halfway", () => {
  const dawn = clockLight(6.5)
  assert.ok(dawn.daylight > 0 && dawn.daylight < 1)
  assert.ok(dawn.warmth > 0.5)
  assert.ok(clockLight(19.5).warmth > 0.5)
})

test("day and night pin the light; rain keeps the clock's light", () => {
  assert.deepEqual(targetMood("day", at(2)), { daylight: 1, rain: 0, warmth: 0 })
  assert.deepEqual(targetMood("night", at(12)), { daylight: 0, rain: 0, warmth: 0 })
  assert.deepEqual(targetMood("rain", at(12)), { daylight: 1, rain: 1, warmth: 0 })
  assert.equal(targetMood("auto", at(2)).daylight, 0)
})

test("a mood change has mostly faded in after two seconds", () => {
  const from = { daylight: 0, rain: 0, warmth: 0 }
  const to = { daylight: 1, rain: 1, warmth: 0 }
  const half = easeMood(from, to, 500)
  assert.ok(half.daylight > 0.2 && half.daylight < 0.9)
  assert.ok(easeMood(from, to, 2000).rain >= 0.95)
})
