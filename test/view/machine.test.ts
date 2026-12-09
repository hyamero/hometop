import assert from "node:assert/strict"
import { test } from "node:test"
import { fixtureState } from "./fixture-state.ts"
import { hover, open, screenText } from "./helpers.ts"

const rowOf = (lines: string[], label: string) => lines.find((line) => new RegExp(`│ ${label} `).test(line)) ?? ""

test("the overview shows cpu, gpu, memory, network and disk in one compact panel", () => {
  const lines = open(fixtureState(), 120, 40).screen()
  const screen = lines.join("\n")
  assert.match(screen, /This Mac/)
  assert.match(screen, /up 7d 4h/)
  assert.match(rowOf(lines, "CPU"), /23%/)
  assert.match(rowOf(lines, "GPU"), /62%/)
  assert.match(rowOf(lines, "MEM"), /14\.2\/32G.*● normal/)
  assert.match(rowOf(lines, "NET"), /↓ ?1\.2M\/s.*↑ ?80K\/s/)
  assert.match(rowOf(lines, "DISK"), /61%/)
})

test("the compact panel replaces the big cpu and network graphs", () => {
  const screen = screenText(open(fixtureState(), 120, 40))
  assert.doesNotMatch(screen, /╭ CPU/)
  assert.doesNotMatch(screen, /╭ Network/)
})

test("the panel has no gpu row when the gpu is unknown", () => {
  const state = fixtureState()
  if (state.system) state.system.gpu = null
  assert.equal(rowOf(open(state, 120, 40).screen(), "GPU"), "")
})

test("the 80×24 overview keeps cpu, memory and network in the panel", () => {
  const lines = open(fixtureState()).screen()
  for (const label of ["CPU", "MEM", "NET"]) assert.notEqual(rowOf(lines, label), "", label)
})

test("hovering the memory row breaks memory down", () => {
  const app = open(fixtureState(), 120, 40)
  const at = app.find("MEM")
  assert.ok(at)
  hover(app, at.x + 10, at.y)
  const screen = screenText(app)
  assert.match(screen, /compressed\s+4\.7G/)
  assert.match(screen, /pressure\s+normal/)
})

test("hovering the cpu row shows the busiest core", () => {
  const app = open(fixtureState(), 120, 40)
  const at = app.find("CPU")
  assert.ok(at)
  hover(app, at.x + 10, at.y)
  assert.match(screenText(app), /busiest core\s+41%/)
})
