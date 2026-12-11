import { accessSync, constants, statSync } from "node:fs"
import { homedir } from "node:os"
import { delimiter, join } from "node:path"

export type Env = {
  home: string
  path: string
  cacheHome: string
  dataHome: string
  vars: NodeJS.ProcessEnv
}

export function currentEnv(): Env {
  const home = homedir()
  return {
    home,
    path: process.env.PATH ?? "",
    cacheHome: process.env.XDG_CACHE_HOME || join(home, ".cache"),
    dataHome: process.env.XDG_DATA_HOME || join(home, ".local", "share"),
    vars: process.env,
  }
}

export function cacheDir(env: Env): string {
  return join(env.cacheHome, "hometop")
}

function isExecutableFile(path: string): boolean {
  try {
    if (!statSync(path).isFile()) return false
    accessSync(path, constants.X_OK)
    return true
  } catch {
    return false
  }
}

export function which(env: Env, command: string): string | null {
  for (const dir of env.path.split(delimiter)) {
    if (!dir) continue
    const candidate = join(dir, command)
    if (isExecutableFile(candidate)) return candidate
  }
  return null
}

export function exists(path: string): boolean {
  try {
    statSync(path)
    return true
  } catch {
    return false
  }
}
