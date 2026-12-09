import assert from "node:assert/strict"
import { mkdtempSync, readFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { firstJsonReply } from "../../src/core/lines.ts"

const node = process.execPath

function isAlive(pid: number): boolean {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

test("firstJsonReply resolves with the first picked message", async () => {
  const script = `
    process.stdout.write("starting up\\n")
    process.stdout.write(JSON.stringify({ method: "x" }) + "\\n")
    process.stdin.once("data", () => process.stdout.write(JSON.stringify({ id: 2, ok: true }) + "\\n"))
    setInterval(() => {}, 1000)
  `
  const result = await firstJsonReply({
    command: node,
    args: ["-e", script],
    stdinLines: ["hello"],
    pick: (message) => ((message as { id?: number }).id === 2 ? message : undefined),
  })
  assert.deepEqual(result, { id: 2, ok: true })
})

test("firstJsonReply rejects on timeout and kills the child", async () => {
  const pidFile = join(mkdtempSync(join(tmpdir(), "hometop-lines-")), "pid")
  await assert.rejects(
    firstJsonReply({
      command: node,
      args: ["-e", `require("fs").writeFileSync(${JSON.stringify(pidFile)}, String(process.pid)); setInterval(() => {}, 1000)`],
      stdinLines: [],
      pick: () => undefined,
      timeoutMs: 300,
    }),
    /timed out/,
  )
  await new Promise((resolve) => setTimeout(resolve, 50))
  assert.equal(isAlive(Number(readFileSync(pidFile, "utf8"))), false)
})

test("firstJsonReply rejects when the child exits before a match", async () => {
  await assert.rejects(
    firstJsonReply({ command: node, args: ["-e", "process.exit(1)"], stdinLines: [], pick: () => undefined }),
    /exited/,
  )
})

test("firstJsonReply rejects when the command is missing", async () => {
  await assert.rejects(
    firstJsonReply({ command: "hometop-no-such-command", args: [], stdinLines: [], pick: () => undefined }),
  )
})
