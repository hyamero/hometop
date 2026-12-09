import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { test } from "node:test"
import { parseCopilotUser } from "../../src/providers/copilot.ts"

const body = JSON.parse(readFileSync(new URL("../fixtures/copilot/user.json", import.meta.url), "utf8"))
const resetsAt = new Date(2027, 0, 1).getTime()

test("parseCopilotUser keeps only quota windows", () => {
  assert.deepEqual(parseCopilotUser(body), {
    plan: "individual",
    windows: [{ id: "chat", label: "chat", usedPercent: 0, resetsAt }],
    notes: [],
  })
})

test("premium requests come first and report overage", () => {
  const premium = { entitlement: 300, remaining: 251, percent_remaining: 83.7, has_quota: true, unlimited: false, overage_count: 4 }
  const limits = parseCopilotUser({ ...body, quota_snapshots: { ...body.quota_snapshots, premium_interactions: premium } })
  assert.deepEqual(limits.windows, [
    { id: "premium", label: "premium", usedPercent: 16.3, resetsAt },
    { id: "chat", label: "chat", usedPercent: 0, resetsAt },
  ])
  assert.deepEqual(limits.notes, ["premium overage 4"])
})

test("parseCopilotUser throws when every quota is unlimited", () => {
  const unlimited = { entitlement: 0, remaining: 0, percent_remaining: 100, unlimited: true, has_quota: false, overage_count: 0 }
  const snapshots = { chat: unlimited, completions: unlimited, premium_interactions: unlimited }
  assert.throws(() => parseCopilotUser({ ...body, quota_snapshots: snapshots }))
  assert.throws(() => parseCopilotUser({ message: "Not Found" }))
})
