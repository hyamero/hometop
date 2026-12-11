import assert from "node:assert/strict"
import { test } from "node:test"
import { greeting } from "../../src/core/greeting.ts"
import { bannerBitmap, wordmarkBitmap } from "../../src/view/banner.ts"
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
  assert.ok(wide.includes(`${greeting(fixtureState().now, "octo")} · Wed 9 Dec 18:42`))
  const narrow = open(state, 60, 24).screen()[0] ?? ""
  assert.match(narrow, /Wed 9 Dec 18:42/)
  assert.ok(!narrow.includes(greeting(fixtureState().now, "octo")))
})

test("a wide overview greets the user by name in the mac box, with no pixel lettering", () => {
  const lines = open(fixtureState(), 200, 50).screen().slice(2, 9).join("\n")
  assert.ok(lines.includes(greeting(fixtureState().now, "octo")))
  assert.doesNotMatch(lines, /[█▀▄]{2}/)
})

test("with the name box shown, the greeting and clock live only in it", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  assert.doesNotMatch(lines[0] ?? "", /octo|18:42/)
  assert.match(lines.slice(2, 9).join("\n"), /Wed 9 Dec 18:42/)
})

test("the 80×24 overview has no banner", () => {
  const lines = open(fixtureState(), 80, 24).screen()
  assert.match(lines[2] ?? "", /¹mac/)
  assert.doesNotMatch(lines.slice(3, 9).join("\n"), /▀/)
})

test("a narrow header still shows the name beside the clock", () => {
  const header = open(fixtureState(), 80, 24).screen()[0] ?? ""
  assert.match(header, /octo · Wed 9 Dec 18:42/)
})

test("the banner stacks today's stats when they do not fit on one line", () => {
  const state = fixtureState()
  state.owner = { override: "hyamero", account: "" }
  const lines = open(state, 160, 50).screen().slice(1, 14).join("\n")
  assert.match(lines, /2-day streak/)
  assert.match(lines, /2\.0M tokens today/)
})

test("the active tab is underlined in a padding row above the boxes", () => {
  const state = fixtureState()
  state.tab = 1
  const lines = open(state, 120, 40).screen()
  const system = (lines[0] ?? "").indexOf("System")
  assert.equal(lines[1]?.slice(system - 1, system + 7), "▔".repeat(8))
  assert.equal(lines[1]?.replaceAll("▔", "").trim(), "")
  assert.match(lines[2] ?? "", /¹cpu/)
})
