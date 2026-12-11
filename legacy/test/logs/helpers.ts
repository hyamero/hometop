import { appendFileSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"
import type { Env } from "../../src/core/paths.ts"
import type { RollupEntry, ToolId } from "../../src/core/types.ts"

const fixture = (path: string) => new URL(`../fixtures/${path}`, import.meta.url)

export const claudeFile = (env: Env) => join(env.home, ".claude/projects/p1/a.jsonl")

function place(target: string, source: URL | string) {
  mkdirSync(dirname(target), { recursive: true })
  if (typeof source === "string") writeFileSync(target, source)
  else copyFileSync(source, target)
}

export function fixtureHome(): Env {
  const home = mkdtempSync(join(tmpdir(), "hometop-scan-"))
  const env: Env = { home, path: "", cacheHome: join(home, ".cache"), dataHome: join(home, ".local/share"), vars: {} }
  place(claudeFile(env), fixture("claude/session.jsonl"))
  const firstClaudeLine = readFileSync(fixture("claude/session.jsonl"), "utf8").split("\n")[0]
  place(join(home, ".claude/projects/p2/b.jsonl"), `${firstClaudeLine}\n`)
  place(join(home, ".codex/sessions/2026/12/03/rollout-2026-12-03T03-14-10-abc.jsonl"), fixture("codex/rollout-2026-12-03T03-14-10-abc.jsonl"))
  place(join(home, ".gemini/tmp/h/chats/session-1.jsonl"), fixture("gemini/session-new.jsonl"))
  place(join(home, ".gemini/tmp/h/chats/session-0.json"), fixture("gemini/session-old.json"))
  return env
}

export function append(path: string, text: string) {
  appendFileSync(path, text)
}

export type Totals = { input: number; output: number; cacheWrite: number; cacheRead: number }

export function totalsByTool(entries: RollupEntry[]): Partial<Record<ToolId, Totals>> {
  const totals: Partial<Record<ToolId, Totals>> = {}
  for (const entry of entries) {
    const sum = (totals[entry.tool] ??= { input: 0, output: 0, cacheWrite: 0, cacheRead: 0 })
    sum.input += entry.input
    sum.output += entry.output
    sum.cacheWrite += entry.cacheWrite
    sum.cacheRead += entry.cacheRead
  }
  return totals
}

export const fixtureTotals = {
  claude: { input: 2 + 10, output: 482 + 20, cacheWrite: 27527, cacheRead: 21759 + 100 },
  codex: { input: 16493, output: 142, cacheWrite: 0, cacheRead: 7040 },
  gemini: { input: 4050, output: 420, cacheWrite: 0, cacheRead: 8000 },
}

export const extraClaudeLine = (id: string, input: number, requestId = `req_${id}`) =>
  `${JSON.stringify({
    type: "assistant",
    timestamp: "2026-12-07T05:00:00.000Z",
    requestId,
    message: { id, model: "claude-opus-5-5", usage: { input_tokens: input, output_tokens: 1, cache_creation_input_tokens: 0, cache_read_input_tokens: 0 } },
  })}\n`
