import assert from "node:assert/strict"
import { test } from "node:test"
import { recordProcesses } from "../../src/state.ts"
import { fixtureState } from "./fixture-state.ts"
import { open } from "./helpers.ts"

function systemTab(columns: number, rows: number) {
  const state = fixtureState()
  state.tab = 1
  return { state, app: open(state, columns, rows) }
}

const headerRow = (lines: string[]) => lines.findIndex((line) => /PID +PROGRAM/.test(line))
const procBottom = (lines: string[], header: number) => lines.findIndex((line, index) => index > header && /╰/.test(line))

test("a wide proc box shows pid, program, command, user, memory and cpu", () => {
  const lines = systemTab(200, 50).app.screen()
  const header = headerRow(lines)
  assert.match(lines[header] ?? "", /PID +PROGRAM +COMMAND +USER +MEM +▼CPU%/)
  const first = lines[header + 1] ?? ""
  assert.match(first, /409 WindowServer +\/System\/Library\/PrivateFrameworks.* _windowserver +70M .*45\.7/)
})

test("a narrow proc box keeps pid, program, memory and cpu", () => {
  const lines = systemTab(80, 30).app.screen()
  const header = lines[headerRow(lines)] ?? ""
  assert.match(header, /PID +PROGRAM +MEM +▼CPU%/)
  assert.doesNotMatch(header, /COMMAND|USER/)
})

test("the sorted column is marked, and r reverses the order", () => {
  const { app } = systemTab(200, 50)
  assert.match(app.screen()[headerRow(app.screen())] ?? "", /▼CPU%/)
  app.press("r")
  const lines = app.screen()
  assert.match(lines[headerRow(lines)] ?? "", /▲CPU%/)
  assert.match(lines[headerRow(lines) + 1] ?? "", /Dock/)
})

test("up and down move a highlighted row, and the bottom border counts it", () => {
  const { app } = systemTab(200, 50)
  app.press("down")
  app.press("down")
  const lines = app.screen()
  const header = headerRow(lines)
  assert.match(lines[procBottom(lines, header)] ?? "", /┤3\/8├/)
  const nameColumn = (lines[header + 3] ?? "").indexOf("node")
  assert.notEqual(app.cell(nameColumn, header + 3).bg, app.cell(nameColumn, header + 2).bg, "the third row is highlighted")
})

test("each process keeps a short cpu history, and gone processes drop theirs", () => {
  const state = fixtureState()
  const [first, second] = state.processes
  if (!first || !second) throw new Error("fixture has processes")
  recordProcesses(state, [first, second])
  recordProcesses(state, [{ ...first, cpu: 50 }])
  assert.deepEqual(state.procHistory.get(first.pid), [first.cpu, 50])
  assert.equal(state.procHistory.has(second.pid), false)
})
