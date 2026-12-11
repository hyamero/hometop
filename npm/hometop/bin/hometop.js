#!/usr/bin/env node
const { spawnSync } = require("node:child_process")

function binaryPath() {
  if (process.platform !== "darwin") return undefined
  try {
    return require.resolve(`@hyamero/hometop-darwin-${process.arch}/bin/hometop`)
  } catch {
    return undefined
  }
}

const binary = binaryPath()
if (!binary) {
  console.error(`hometop runs on macOS (Apple silicon or Intel); no binary is installed for ${process.platform}-${process.arch}.`)
  console.error("If this is a Mac, reinstall without --omit=optional.")
  process.exit(1)
}

const { status, signal, error } = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" })
if (error) {
  console.error(error.message)
  process.exit(1)
}
if (signal) process.kill(process.pid, signal)
process.exit(status ?? 1)
