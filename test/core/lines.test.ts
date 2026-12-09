import assert from "node:assert/strict"
import { mkdtempSync, readFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { runLines } from "../../src/core/lines.ts"

const node = process.execPath

function isAlive(pid: number): boolean {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

test("runLines resolves with the first picked message", async () => {
  const script = `
    process.stdout.write("starting up\\n")
    process.stdout.write(JSON.stringify({ method: "x" }) + "\\n")
    process.stdin.once("data", () => process.stdout.write(JSON.stringify({ id: 2, ok: true }) + "\\n"))
    setInterval(() => {}, 1000)
  `
  const result = await runLines({
    command: node,
    args: ["-e", script],
    send: ["hello"],
    pick: (message) => ((message as { id?: number }).id === 2 ? message : undefined),
  })
  assert.deepEqual(result, { id: 2, ok: true })
})

test("runLines rejects on timeout and kills the child", async () => {
  const pidFile = join(mkdtempSync(join(tmpdir(), "hometop-lines-")), "pid")
  await assert.rejects(
    runLines({
      command: node,
      args: ["-e", `require("fs").writeFileSync(${JSON.stringify(pidFile)}, String(process.pid)); setInterval(() => {}, 1000)`],
      send: [],
      pick: () => undefined,
      timeoutMs: 300,
    }),
    /timed out/,
  )
  await new Promise((resolve) => setTimeout(resolve, 50))
  assert.equal(isAlive(Number(readFileSync(pidFile, "utf8"))), false)
})

test("runLines rejects when the child exits before a match", async () => {
  await assert.rejects(
    runLines({ command: node, args: ["-e", "process.exit(1)"], send: [], pick: () => undefined }),
    /exited/,
  )
})

test("runLines rejects when the command is missing", async () => {
  await assert.rejects(
    runLines({ command: "hometop-no-such-command", args: [], send: [], pick: () => undefined }),
  )
})
