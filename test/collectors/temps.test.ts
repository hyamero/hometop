import assert from "node:assert/strict"
import { EventEmitter } from "node:events"
import { readFileSync } from "node:fs"
import { PassThrough } from "node:stream"
import { test } from "node:test"
import { canReadTemps, parseTempsLine, startTemps, type Temps } from "../../src/collectors/temps.ts"

const fixture = readFileSync(new URL("../fixtures/system/temps.jsonl", import.meta.url), "utf8").trim().split("\n")

test("parses the helper's lines", () => {
  assert.deepEqual(parseTempsLine(fixture[0] ?? ""), { cpu: { mean: 44.2, max: 47.5 }, ssd: 41, battery: 35.6 })
  assert.deepEqual(parseTempsLine(fixture[1] ?? ""), { cpu: { mean: 45.1, max: 49 }, ssd: 41, battery: null })
})

test("garbage and impossible readings are dropped", () => {
  assert.equal(parseTempsLine("not json"), null)
  assert.equal(parseTempsLine("[]"), null)
  assert.deepEqual(parseTempsLine('{"cpu":{"mean":-22,"max":40},"ssd":200,"battery":"hot"}'), { cpu: null, ssd: null, battery: null })
})

test("temperatures need the developer tools", () => {
  assert.equal(canReadTemps(() => ({ status: 0 }), "darwin"), true)
  assert.equal(canReadTemps(() => ({ status: 2 }), "darwin"), false)
  assert.equal(canReadTemps(() => ({ status: 0 }), "linux"), false)
})

function fakeHelper() {
  const child = Object.assign(new EventEmitter(), { stdout: new PassThrough(), killed: false, kill: () => {} })
  child.kill = () => {
    child.killed = true
  }
  return child
}

test("the helper's lines arrive as readings and a dead helper waits five minutes to restart", async () => {
  const children: ReturnType<typeof fakeHelper>[] = []
  const timers: number[] = []
  const readings: (Temps | null)[] = []
  let clock = 1_000_000
  const handle = startTemps(2000, (temps) => readings.push(temps), {
    spawn: () => {
      const child = fakeHelper()
      children.push(child)
      return child
    },
    now: () => clock,
    schedule: (_run, ms) => {
      timers.push(ms)
      return 0
    },
  })
  const first = children[0]
  assert.ok(first)
  first.stdout.write(`${fixture[0]}\n${fixture[1]}\n`)
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(readings.length, 2)
  clock += 10_000
  first.emit("exit", 1)
  assert.equal(readings.at(-1), null, "a dead helper's last reading is cleared")
  assert.equal(children.length, 1)
  assert.deepEqual(timers, [290_000])
  handle.stop()
})

test("stopping kills a running helper", () => {
  const child = fakeHelper()
  startTemps(2000, () => {}, { spawn: () => child }).stop()
  assert.equal(child.killed, true)
})
