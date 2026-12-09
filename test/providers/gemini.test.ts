import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { test } from "node:test"
import { gemini, geminiLegacy, parseGeminiDocument, parseGeminiLine } from "../../src/providers/gemini.ts"

const fixture = (name: string) => readFileSync(new URL(`../fixtures/gemini/${name}`, import.meta.url), "utf8")
const file = { path: "/h/.gemini/tmp/abc/chats/session-1.jsonl" }
const record = {
  tool: "gemini",
  model: "gemini-3-pro",
  time: Date.parse("2026-12-08T10:00:00.000Z"),
  input: 4050,
  cacheRead: 8000,
  cacheWrite: 0,
  output: 420,
  reasoning: 120,
  dedupKey: "gemini:7b1c2d3e-0000-4000-8000-000000000001",
}

test("parseGeminiLine counts gemini messages with tokens only", () => {
  const lines = fixture("session-new.jsonl").split("\n").filter(Boolean)
  assert.deepEqual(
    lines.map((line) => parseGeminiLine(line, file)),
    [null, null, null, record, null, null],
  )
})

test("parseGeminiDocument reads the legacy messages array", () => {
  assert.deepEqual(parseGeminiDocument(fixture("session-old.json"), file), [record])
  assert.deepEqual(parseGeminiDocument("{not json", file), [])
})

test("a gemini message without a model is unknown", () => {
  const line = JSON.stringify({ id: "x", timestamp: "2026-12-08T10:00:00.000Z", type: "gemini", tokens: { input: 1, output: 1 } })
  assert.equal(parseGeminiLine(line, file)?.model, "unknown")
})

test("gemini sources match chat files", () => {
  const usage = gemini.usage
  assert.ok(usage?.kind === "jsonl" && usage.match("/h/.gemini/tmp/abc/chats/session-1.jsonl"))
  assert.ok(usage?.kind === "jsonl" && !usage.match("/h/.gemini/tmp/abc/logs.json"))
  assert.ok(geminiLegacy.kind === "json" && geminiLegacy.match("/h/.gemini/tmp/abc/chats/session-1.json"))
  assert.ok(usage?.kind === "jsonl" && usage.prefilter === '"tokens"')
})
