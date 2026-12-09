import assert from "node:assert/strict"
import { writeFileSync } from "node:fs"
import { join } from "node:path"
import { test } from "node:test"
import { startUsageWorker, type WorkerMessage } from "../../src/logs/client.ts"
import { fixtureHome, fixtureTotals, totalsByTool } from "./helpers.ts"

test("the worker posts usage for the fixture home", async () => {
  const env = fixtureHome()
  let resolveUsage: (message: Extract<WorkerMessage, { type: "usage" }>) => void = () => {}
  const usage = new Promise<Extract<WorkerMessage, { type: "usage" }>>((resolve) => {
    resolveUsage = resolve
  })
  const worker = startUsageWorker(env, (message) => {
    if (message.type === "usage" && message.entries.length > 0) resolveUsage(message)
  })
  const timeout = new Promise<never>((_, reject) => setTimeout(() => reject(new Error("no usage within 5 s")), 5000).unref())
  const message = await Promise.race([usage, timeout])
  assert.deepEqual(totalsByTool(message.entries), fixtureTotals)
  assert.equal(message.codexLimits?.limits.plan, "team")
  await worker.stop()
})

test("an unwritable cache still posts usage and reports the error", async () => {
  const env = fixtureHome()
  writeFileSync(join(env.home, "not-a-dir"), "")
  env.cacheHome = join(env.home, "not-a-dir")
  const seen: WorkerMessage[] = []
  let done: () => void = () => {}
  const both = new Promise<void>((resolve) => {
    done = resolve
  })
  const worker = startUsageWorker(env, (message) => {
    seen.push(message)
    const usage = seen.some((m) => m.type === "usage" && m.entries.length > 0)
    const error = seen.some((m) => m.type === "error")
    if (usage && error) done()
  })
  const timeout = new Promise<never>((_, reject) => setTimeout(() => reject(new Error("no usage and error within 5 s")), 5000).unref())
  await Promise.race([both, timeout])
  const error = seen.find((m) => m.type === "error")
  assert.match(error?.type === "error" ? error.message : "", /cache/)
  await worker.stop()
})
