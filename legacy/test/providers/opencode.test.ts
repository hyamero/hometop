import assert from "node:assert/strict"
import { mkdtempSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { DatabaseSync } from "node:sqlite"
import { test } from "node:test"
import { readOpencode } from "../../src/providers/opencode.ts"

const completed = {
  role: "assistant",
  modelID: "gpt-5.3-codex",
  providerID: "openai",
  tokens: { total: 14133, input: 1767, output: 78, reasoning: 22, cache: { read: 12288, write: 0 } },
  time: { created: 1772782703469, completed: 1772782709478 },
}

function makeDb(): DatabaseSync {
  const db = new DatabaseSync(join(mkdtempSync(join(tmpdir(), "hometop-oc-")), "opencode.db"))
  db.exec("CREATE TABLE message (id text, session_id text, time_created integer, time_updated integer, data text)")
  db.exec("CREATE TABLE credential (id text, secret text)")
  db.exec("INSERT INTO credential VALUES ('c1', 'top-secret')")
  const insert = db.prepare("INSERT INTO message VALUES (?, 's1', ?, ?, ?)")
  insert.run("msg_a", 1772782703469, 1772782709478, JSON.stringify(completed))
  const pending = { ...completed, time: { created: 1772782710000 } }
  insert.run("msg_b", 1772782710000, 1772782710000, JSON.stringify(pending))
  insert.run("msg_c", 1772782700000, 1772782700000, JSON.stringify({ role: "user", time: { created: 1772782700000 } }))
  return db
}

test("readOpencode counts completed assistant messages", () => {
  const db = makeDb()
  assert.deepEqual(readOpencode(db, 0), {
    records: [
      {
        tool: "opencode",
        model: "gpt-5.3-codex",
        time: 1772782703469,
        input: 1767,
        output: 78,
        reasoning: 22,
        cacheRead: 12288,
        cacheWrite: 0,
        dedupKey: "opencode:msg_a",
      },
    ],
    next: 1772782710000,
  })
})

test("readOpencode only reads rows updated after the cursor", () => {
  assert.deepEqual(readOpencode(makeDb(), 1772782710000), { records: [], next: 1772782710000 })
})

test("readOpencode without a message table returns nothing", () => {
  const db = new DatabaseSync(":memory:")
  assert.deepEqual(readOpencode(db, 42), { records: [], next: 42 })
})

test("readOpencode never queries credentials", () => {
  const db = makeDb()
  const statements: string[] = []
  const prepare = db.prepare.bind(db)
  db.prepare = ((sql: string) => {
    statements.push(sql)
    return prepare(sql)
  }) as typeof db.prepare
  readOpencode(db, 0)
  assert.ok(statements.length > 0)
  for (const sql of statements) assert.doesNotMatch(sql, /credential|account|auth/i)
})
