#!/usr/bin/env node
import { version } from "./core/version.ts"

const required = 24
const major = Number(process.versions.node.split(".")[0])

if (process.argv.includes("--version")) {
  console.log(version)
} else if (major < required) {
  console.error(`hometop needs Node.js ${required} or newer (found ${process.versions.node}).`)
  process.exit(1)
} else {
  await import("./app.ts")
}
