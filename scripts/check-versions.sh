#!/bin/sh
# Usage: check-versions.sh <tag> [staged-dir]. Fails unless the tag, Cargo.toml, the launcher and its pins
# (and, given stage-npm.sh output, every staged package) agree.
set -eu
staged_dir=${2:+$(cd "$2" && pwd)}
cd "$(dirname "$0")/.."

cargo_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
launcher_version=$(node -p 'require("./npm/hometop/package.json").version')
platform_pins=$(node -p 'Object.values(require("./npm/hometop/package.json").optionalDependencies).join(" ")')

for pin in $platform_pins; do
  if [ "$pin" != "$cargo_version" ]; then
    echo "optionalDependencies pin $pin but Cargo.toml is $cargo_version"
    exit 1
  fi
done
if [ "$launcher_version" != "$cargo_version" ]; then
  echo "npm/hometop/package.json is $launcher_version but Cargo.toml is $cargo_version"
  exit 1
fi
if [ "${1:-}" != "v$cargo_version" ]; then
  echo "Tag ${1:-<none>} does not match version v$cargo_version"
  exit 1
fi

if [ -n "$staged_dir" ]; then
  for manifest in "$staged_dir"/*/package.json; do
    staged=$(cd "$(dirname "$manifest")" && node -p "require('./package.json').version")
    if [ "$staged" != "$cargo_version" ]; then
      echo "$manifest is $staged but Cargo.toml is $cargo_version"
      exit 1
    fi
  done
fi
