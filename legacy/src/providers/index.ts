import type { Env } from "../core/paths.ts"
import type { ToolId } from "../core/types.ts"
import { claude } from "./claude.ts"
import { codex } from "./codex.ts"
import { copilot } from "./copilot.ts"
import { gemini, geminiLegacy } from "./gemini.ts"
import { opencode } from "./opencode.ts"
import type { Provider, UsageSource } from "./types.ts"

export const providers: Provider[] = [claude, codex, opencode, gemini, copilot]

export function providerFor(tool: ToolId): Provider {
  const provider = providers.find((candidate) => candidate.id === tool)
  if (!provider) throw new Error(`unknown tool ${tool}`)
  return provider
}

export function usageSources(): { tool: ToolId; source: UsageSource }[] {
  const sources = providers.flatMap((provider) => (provider.usage ? [{ tool: provider.id, source: provider.usage }] : []))
  return [...sources, { tool: "gemini", source: geminiLegacy }]
}

export function detectTools(env: Env): ToolId[] {
  return providers.filter((provider) => provider.detect(env)).map((provider) => provider.id)
}
