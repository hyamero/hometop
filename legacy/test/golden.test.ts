import assert from "node:assert/strict"
import { execFile } from "node:child_process"
import { mkdtemp, readdir, readFile, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { fileURLToPath } from "node:url"
import { promisify } from "node:util"

const run = promisify(execFile)
const generator = fileURLToPath(new URL("../scripts/golden.ts", import.meta.url))

async function generate(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "hometop-golden-"))
  await run(process.execPath, [generator, dir], { env: { ...process.env, TZ: "UTC" }, maxBuffer: 64 * 1024 * 1024 })
  return dir
}

async function contents(dir: string): Promise<Map<string, Buffer>> {
  const names = (await readdir(dir, { recursive: true, withFileTypes: true })).filter((entry) => entry.isFile())
  const files = new Map<string, Buffer>()
  for (const entry of names) {
    const path = join(entry.parentPath, entry.name)
    files.set(path.slice(dir.length + 1), await readFile(path))
  }
  return files
}

test("the golden generator writes byte-identical fixtures on every run", async () => {
  const dirs = [await generate(), await generate()]
  try {
    const [first, second] = await Promise.all(dirs.map(contents))
    assert.ok(first && second)
    assert.deepEqual([...first.keys()].sort(), [...second.keys()].sort())
    for (const [name, bytes] of first) assert.ok(bytes.equals(second.get(name) ?? Buffer.alloc(0)), `${name} differs between runs`)
    const overview = first.get(join("screens", "overview-80x24.txt"))?.toString("utf8").split("\n") ?? []
    assert.equal(overview[0], "80 24")
    assert.ok(overview[1]?.startsWith(" hometop"), `line 2 is ${JSON.stringify(overview[1])}`)
  } finally {
    await Promise.all(dirs.map((dir) => rm(dir, { recursive: true, force: true })))
  }
})
