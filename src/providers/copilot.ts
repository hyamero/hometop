import { asNumber, asObject, asString } from "../core/json.ts"
import { runCommand } from "../core/exec.ts"
import { which } from "../core/paths.ts"
import type { LimitWindow, Limits } from "../core/types.ts"
import type { Provider } from "./types.ts"

const quotas = [
  { key: "premium_interactions", id: "premium" },
  { key: "chat", id: "chat" },
  { key: "completions", id: "completions" },
]

function resetDate(value: string | null): number | null {
  const match = value?.match(/^(\d{4})-(\d{2})-(\d{2})/)
  if (!match) return null
  return new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3])).getTime()
}

export function parseCopilotUser(body: unknown): Limits {
  const user = asObject(body)
  const snapshots = asObject(user?.quota_snapshots)
  const resetsAt = resetDate(asString(user?.quota_reset_date))
  const windows: LimitWindow[] = []
  const notes: string[] = []
  for (const { key, id } of quotas) {
    const quota = asObject(snapshots?.[key])
    if (!quota || quota.has_quota !== true || quota.unlimited === true || asNumber(quota.entitlement) <= 0) continue
    const usedPercent = Math.round((100 - asNumber(quota.percent_remaining)) * 10) / 10
    windows.push({ id, label: id, usedPercent, resetsAt })
    const overage = asNumber(quota.overage_count)
    if (overage > 0) notes.push(`${id} overage ${overage}`)
  }
  if (windows.length === 0) throw new Error("no copilot quota")
  return { plan: asString(user?.copilot_plan), windows, notes }
}

export const copilot: Provider = {
  id: "copilot",
  name: "Copilot",
  detect: (env) => which(env, "gh") !== null,
  limits: {
    probe: async () => parseCopilotUser(JSON.parse(await runCommand("gh", ["api", "/copilot_internal/user"]))),
    pace: 600_000,
  },
}
