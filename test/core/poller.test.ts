import assert from "node:assert/strict"
import { mock, test } from "node:test"
import { createPoller } from "../../src/core/poller.ts"

const flush = () => new Promise<void>((resolve) => setImmediate(resolve))

async function advance(ms: number) {
  mock.timers.tick(ms)
  await flush()
}

test("a failing run backs off by doubling, capped, and resets after success", async (t) => {
  mock.timers.enable({ apis: ["setTimeout"] })
  t.after(() => mock.timers.reset())
  let calls = 0
  let failing = true
  const poller = createPoller({
    run: async () => {
      calls++
      if (failing) throw new Error("no")
    },
    delay: () => 1000,
    maxBackoffMs: 3000,
  })
  poller.start()
  await flush()
  assert.equal(calls, 1)
  await advance(999)
  assert.equal(calls, 1)
  await advance(1)
  assert.equal(calls, 2)
  await advance(1999)
  assert.equal(calls, 2)
  await advance(1)
  assert.equal(calls, 3)
  await advance(2999)
  assert.equal(calls, 3)
  await advance(1)
  assert.equal(calls, 4)
  await advance(3000)
  assert.equal(calls, 5)
  failing = false
  await advance(3000)
  assert.equal(calls, 6)
  await advance(1000)
  assert.equal(calls, 7)
  poller.stop()
  await advance(10_000)
  assert.equal(calls, 7)
})

test("now() does not start a second run while one is in flight", async () => {
  let calls = 0
  let release = () => {}
  const poller = createPoller({
    run: () => {
      calls++
      return new Promise<void>((resolve) => {
        release = resolve
      })
    },
    delay: () => 60_000,
  })
  poller.start()
  poller.now()
  poller.now()
  assert.equal(calls, 1)
  release()
  await flush()
  poller.now()
  assert.equal(calls, 2)
  poller.stop()
  release()
})
