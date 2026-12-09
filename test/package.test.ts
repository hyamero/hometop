import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { existsSync, readFileSync } from "node:fs"
import { test } from "node:test"

const root = new URL("../", import.meta.url)
const run = (command: string, args: string[]) => execFileSync(command, args, { cwd: root, encoding: "utf8" })

test("the build produces a runnable bin and a lean package", { timeout: 120_000 }, () => {
  run("npm", ["run", "--silent", "build:js"])
  const main = new URL("dist/main.js", root)
  assert.ok(readFileSync(main, "utf8").startsWith("#!/usr/bin/env node"))
  assert.equal(run(process.execPath, [main.pathname, "--version"]).trim(), "0.1.0")
  assert.ok(existsSync(new URL("dist/logs/worker.js", root)))
  const [pack] = JSON.parse(run("npm", ["pack", "--dry-run", "--json", "--silent"]))
  const files: string[] = pack.files.map((file: { path: string }) => file.path)
  assert.ok(files.includes("dist/main.js"))
  assert.ok(files.includes("NOTICE"))
  assert.ok(files.includes("helpers/temps.swift"))
  assert.ok(files.includes("LICENSE"))
  for (const file of files) assert.doesNotMatch(file, /^(src|test|docs|scripts)\//)
})
