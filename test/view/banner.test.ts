import assert from "node:assert/strict"
import { test } from "node:test"
import { bannerBitmap, bannerColors, wordmarkBitmap } from "../../src/view/banner.ts"
import { PANEL } from "../../src/view/palette.ts"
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

const inked = (row: string | undefined) => row?.includes("#") ?? false

test("the wordmark sets lowercase letters on one baseline, with ascenders and descenders", () => {
  const h = wordmarkBitmap("h")
  const o = wordmarkBitmap("o")
  const y = wordmarkBitmap("y")
  for (const rows of [h, o, y]) assert.equal(rows.length, 14)
  assert.ok(inked(h[0]), "h rises to the top row")
  assert.ok(!inked(o[2]) && inked(o[3]), "o starts at the x-height")
  assert.ok(inked(o[10]) && !inked(o[11]), "o sits on the baseline")
  assert.ok(inked(y[13]), "y drops below the baseline")
  assert.deepEqual(wordmarkBitmap("HYAMERO"), wordmarkBitmap("hyamero"))
})

test("every letter, digit and mark has its own wordmark glyph", () => {
  const unknown = wordmarkBitmap("é")
  for (const char of "abcdefghijklmnopqrstuvwxyz0123456789-_. ") {
    const rows = wordmarkBitmap(char)
    assert.equal(rows.length, 14, char)
    assert.ok(rows.every((row) => row.length === rows[0]?.length), `${char} is square`)
    assert.notDeepEqual(rows, unknown, `${char} has a glyph`)
  }
})

test("wordmark letters sit two columns apart", () => {
  const pair = wordmarkBitmap("ll")
  assert.ok(pair.every((row) => row.slice(2, 4) === ".."))
  assert.equal(pair[0], "##..##")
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

test("the wide banner writes the name as a flat white wordmark ending in a green stop", () => {
  const { app, colors } = bannerCells(200, 50, 2, 12)
  assert.match(app.screen()[1] ?? "", /¹mac/)
  assert.ok([...colors].some((color) => near(color, bannerColors.letters)), "letters")
  assert.ok([...colors].some((color) => near(color, bannerColors.stop)), "stop")
  const flat = [bannerColors.letters, bannerColors.stop, PANEL]
  assert.deepEqual([...colors].filter((color) => !flat.some((ink) => near(color, ink))), [], "no gradient, shadow or sparkle")
})

function letterRows(columns: number, name: string): number {
  const state = fixtureState()
  state.owner = { override: name, account: "" }
  const app = open(state, columns, 50)
  let rows = 0
  for (let y = 2; y < 12; y++) {
    const cells = Array.from({ length: columns }, (_, x) => app.cell(x, y)).filter((cell) => "▀▄█".includes(cell.text))
    if (cells.some((cell) => near(String(cell.fg), bannerColors.letters) || near(String(cell.bg), bannerColors.letters))) rows++
  }
  return rows
}

test("a name too long for the wordmark falls back to the small letters", () => {
  assert.ok(letterRows(200, "hyamero") >= 7, "the wordmark is fourteen pixels tall")
  assert.equal(letterRows(200, "hyamerohyamero"), 3)
})

test("the banner stacks today's stats when they do not fit on one line", () => {
  const state = fixtureState()
  state.owner = { override: "hyamero", account: "" }
  const lines = open(state, 160, 50).screen().slice(1, 14).join("\n")
  assert.match(lines, /2-day streak/)
  assert.match(lines, /2\.0M tokens today/)
})
