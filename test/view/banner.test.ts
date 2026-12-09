import assert from "node:assert/strict"
import { test } from "node:test"
import { bannerBitmap, bannerColors } from "../../src/view/banner.ts"
import { fixtureState } from "./fixture-state.ts"
import { open } from "./helpers.ts"

test("bannerBitmap spells a name in the pixel font, case-insensitively", () => {
  assert.deepEqual(bannerBitmap("Hi"), [
    "#..#.###",
    "#..#..#.",
    "####..#.",
    "#..#..#.",
    "#..#.###",
  ])
})

test("bannerBitmap draws unknown characters as a box", () => {
  assert.deepEqual(bannerBitmap("é"), ["###", "#.#", "#.#", "#.#", "###"])
})

test("the header greets the user by name when no name box is shown", () => {
  const state = fixtureState()
  state.tab = 1
  const wide = open(state, 120, 40).screen()[0] ?? ""
  assert.match(wide, /good evening, octo · Wed 9 Dec 18:42/)
  const narrow = open(state, 60, 24).screen()[0] ?? ""
  assert.match(narrow, /Wed 9 Dec 18:42/)
  assert.doesNotMatch(narrow, /good evening/)
})

test("a tall overview shows the name banner above the cards", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  const bannerRows = lines.slice(2, 9).join("\n")
  assert.match(bannerRows, /[█▀▄]{2}/)
  assert.match(bannerRows, /good evening/)
})

test("with the name box shown, the greeting and clock live only in it", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  assert.doesNotMatch(lines[0] ?? "", /good evening|octo|18:42/)
  assert.match(lines.slice(2, 9).join("\n"), /Wed 9 Dec 18:42/)
})

test("the 80×24 overview has no banner", () => {
  const lines = open(fixtureState(), 80, 24).screen()
  assert.match(lines[1] ?? "", /¹mac/)
  assert.doesNotMatch(lines.slice(2, 8).join("\n"), /▀/)
})

test("a narrow header still shows the name beside the clock", () => {
  const header = open(fixtureState(), 80, 24).screen()[0] ?? ""
  assert.match(header, /octo · Wed 9 Dec 18:42/)
})

function near(cellColor: string, color: number): boolean {
  const value = Number.parseInt(cellColor.slice(1), 16)
  return [16, 8, 0].every((shift) => Math.abs(((value >> shift) & 255) - ((color >> shift) & 255)) <= 12)
}

function bannerCells(columns: number, rows: number, top: number, bottom: number) {
  const app = open(fixtureState(), columns, rows)
  const colors = new Set<string>()
  for (let y = top; y < bottom; y++) {
    for (let x = 0; x < columns; x++) {
      const cell = app.cell(x, y)
      if (cell.text === "▀") {
        colors.add(String(cell.fg))
        colors.add(String(cell.bg))
      }
    }
  }
  return { app, colors }
}

test("the wide banner is an 8-bit title in the mac box with a drop shadow and a highlight", () => {
  const { app, colors } = bannerCells(200, 50, 2, 12)
  assert.match(app.screen()[1] ?? "", /¹mac/)
  assert.ok([...colors].some((color) => near(color, bannerColors.shadow)), "shadow")
  assert.ok([...colors].some((color) => near(color, bannerColors.highlight)), "highlight")
})

test("the banner stacks today's stats when they do not fit on one line", () => {
  const state = fixtureState()
  state.owner = { override: "hyamero", account: "" }
  const lines = open(state, 160, 50).screen().slice(1, 14).join("\n")
  assert.match(lines, /2-day streak/)
  assert.match(lines, /2\.0M tokens today/)
})
