import assert from "node:assert/strict"
import { mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { configPath, defaultConfig, loadConfig, parseConfig, saveConfig } from "../../src/core/config.ts"
import type { Env } from "../../src/core/paths.ts"

const defaults = defaultConfig()

test("a saved config loads back the same", () => {
  const path = join(mkdtempSync(join(tmpdir(), "hometop-config-")), "nested", "config.json")
  const config = { ...defaults, hidden: { ...defaults.hidden, overview: ["github"] }, untickedTools: ["copilot" as const], intervalMs: 5000 as const }
  saveConfig(path, config)
  assert.deepEqual(loadConfig(path, defaults), config)
})

test("a missing or broken file gives the defaults", () => {
  const dir = mkdtempSync(join(tmpdir(), "hometop-config-"))
  assert.deepEqual(loadConfig(join(dir, "missing.json"), defaults), defaults)
  writeFileSync(join(dir, "broken.json"), "{")
  assert.deepEqual(loadConfig(join(dir, "broken.json"), defaults), defaults)
})

test("bad fields fall back one by one and unknown ids are dropped", () => {
  const config = parseConfig(JSON.stringify({ intervalMs: 7, untickedTools: ["nope", "codex"], hidden: { system: ["proc", "x"] }, temps: "yes" }), defaults)
  assert.equal(config.intervalMs, 2000)
  assert.deepEqual(config.untickedTools, ["codex"])
  assert.deepEqual(config.hidden.system, ["proc"])
  assert.deepEqual(config.hidden.overview, [])
  assert.equal(config.temps, null)
})

test("temperatures stay unset until the user picks, so a later xcode install turns them on", () => {
  assert.equal(defaultConfig().temps, null)
  assert.equal(parseConfig(JSON.stringify({ temps: null }), defaults).temps, null)
  assert.equal(parseConfig(JSON.stringify({ temps: false }), defaults).temps, false)
})

test("the config lives under XDG_CONFIG_HOME, else ~/.config", () => {
  const env = (vars: NodeJS.ProcessEnv): Env => ({ home: "/h", path: "", cacheHome: "/h/.cache", dataHome: "/h/.local/share", vars })
  assert.equal(configPath(env({ XDG_CONFIG_HOME: "/x" })), "/x/hometop/config.json")
  assert.equal(configPath(env({})), "/h/.config/hometop/config.json")
})

test("the wallpaper defaults to the nebula, following the clock", () => {
  const wallpaper = { scene: "nebula", fish: "auto", mood: "auto" }
  assert.deepEqual(defaultConfig().wallpaper, wallpaper)
  assert.deepEqual(parseConfig(JSON.stringify({}), defaults).wallpaper, wallpaper)
  assert.deepEqual(parseConfig(JSON.stringify({ wallpaper: { scene: "", fish: "sharks", mood: "stormy" } }), defaults).wallpaper, wallpaper)
  assert.deepEqual(parseConfig(JSON.stringify({ wallpaper: { scene: "maple", fish: "ducks", mood: "night" } }), defaults).wallpaper, { scene: "maple", fish: "ducks", mood: "night" })
})

test("a pond that has been taken out moves to the lily pond, keeping its fish and mood", () => {
  for (const scene of ["garden", "lanterns", "frozen", "stream", "zen"]) {
    assert.deepEqual(parseConfig(JSON.stringify({ wallpaper: { scene, fish: "ducks", mood: "night" } }), defaults).wallpaper, { scene: "lily", fish: "ducks", mood: "night" })
  }
})

test("a wallpaper name hometop does not know yet is kept for a script added later", () => {
  assert.deepEqual(parseConfig(JSON.stringify({ wallpaper: { scene: "custom:lava", mood: "rain" } }), defaults).wallpaper, { scene: "custom:lava", fish: "auto", mood: "rain" })
})
