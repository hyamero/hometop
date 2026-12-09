import assert from "node:assert/strict"
import { test } from "node:test"
import { fixtureState } from "./fixture-state.ts"
import { open, screenText } from "./helpers.ts"

const reading = { cpu: { mean: 46.3, max: 51.3 }, ssd: 43, battery: 35.1 }

test("the mac box shows the cpu and ssd temperatures", () => {
  const state = fixtureState()
  state.temps = reading
  const lines = open(state, 100, 40).screen()
  const rowOf = (label: string) => lines.find((line) => new RegExp(`${label} +[━─╸]`).test(line)) ?? ""
  assert.match(rowOf("CPU"), /10 cores  46°C/)
  assert.match(rowOf("DISK"), /194G free  43°C/)
})

test("the system tab shows cpu, ssd and battery temperatures", () => {
  const state = fixtureState()
  state.tab = 1
  state.temps = reading
  const screen = screenText(open(state, 120, 40))
  assert.match(screen, /┤46°C max 51°C├/)
  assert.match(screen, /┤ssd 43°C├/)
  assert.match(screen, /battery 84%.*35°C/)
})

test("no reading draws no temperatures", () => {
  const state = fixtureState()
  assert.doesNotMatch(screenText(open(state, 120, 40)), /°C/)
  state.tab = 1
  assert.doesNotMatch(screenText(open(state, 120, 40)), /°C/)
})
