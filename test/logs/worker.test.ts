import assert from "node:assert/strict"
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
