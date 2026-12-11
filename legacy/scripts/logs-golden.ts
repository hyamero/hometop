/**
 * Records the index cache 0.1.0 saves after scanning a fixture home, for the Rust port's `logs-cache.json`.
 * The home is the scan tests' `fixtureHome()` plus `tests/fixtures/logs`: a symlinked project, odd lines, a second
 * Codex rollout and an OpenCode database. Paths start with `$HOME`; `mtimeMs` and `ino` are zeroed.
 * `node scripts/logs-golden.ts <outDir>`; run with TZ=UTC.
 */
import { cpSync, mkdirSync, mkdtempSync, readFileSync, symlinkSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { DatabaseSync } from "node:sqlite"
import { fileURLToPath } from "node:url"
import { emptyCache, saveCache } from "../src/logs/cache.ts"
import { Rollup } from "../src/logs/rollup.ts"
import { scanAll } from "../src/logs/scan.ts"
import { fixtureHome } from "../test/logs/helpers.ts"

if (process.env.TZ !== "UTC") throw new Error("run with TZ=UTC")
const outDir = process.argv[2]
if (!outDir) throw new Error("usage: node scripts/logs-golden.ts <outDir>")

const extras = fileURLToPath(new URL("../../tests/fixtures/logs/", import.meta.url))
const env = fixtureHome()
cpSync(join(extras, "home"), env.home, { recursive: true })
symlinkSync("p1", join(env.home, ".claude/projects/z-link"))
mkdirSync(join(env.dataHome, "opencode"), { recursive: true })
const db = new DatabaseSync(join(env.dataHome, "opencode/opencode.db"))
db.exec(readFileSync(join(extras, "opencode.sql"), "utf8"))
db.close()

const cache = emptyCache()
await scanAll(env, cache, new Rollup(), () => {})
const cacheDir = mkdtempSync(join(tmpdir(), "hometop-golden-"))
saveCache(cacheDir, cache)

const saved = JSON.parse(readFileSync(join(cacheDir, "index-v1.json"), "utf8"))
const relative = (path: string) => path.replace(env.home, "$HOME")
saved.files = Object.fromEntries(
  Object.entries(saved.files as Record<string, object>).map(([path, cursor]) => [relative(path), { ...cursor, mtimeMs: 0, ino: 0 }]),
)
saved.sqlite = Object.fromEntries(Object.entries(saved.sqlite as Record<string, number>).map(([path, next]) => [relative(path), next]))
writeFileSync(join(outDir, "logs-cache.json"), `${JSON.stringify(saved, null, 2)}\n`)
