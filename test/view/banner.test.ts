import assert from "node:assert/strict"
import { test } from "node:test"
import { bannerBitmap } from "../../src/view/banner.ts"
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

test("the header greets the user by name when there is room", () => {
  const state = fixtureState()
  const wide = open(state, 120, 40).screen()[0] ?? ""
  assert.match(wide, /good evening, octo · Wed 9 Dec 18:42/)
  const narrow = open(state, 80, 24).screen()[0] ?? ""
  assert.match(narrow, /Wed 9 Dec 18:42/)
  assert.doesNotMatch(narrow, /good evening/)
})

test("a tall overview shows the name banner above the cards", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  const bannerRows = lines.slice(2, 9).join("\n")
  assert.match(bannerRows, /[█▀▄]{2}/)
  assert.match(bannerRows, /good evening/)
})

test("the 80×24 overview has no banner", () => {
  const lines = open(fixtureState(), 80, 24).screen()
  assert.match(lines[1] ?? "", /This Mac/)
})

test("a narrow header still shows the name beside the clock", () => {
  const header = open(fixtureState(), 80, 24).screen()[0] ?? ""
  assert.match(header, /octo · Wed 9 Dec 18:42/)
})
