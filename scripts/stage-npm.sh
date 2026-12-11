#!/bin/sh
# Usage: stage-npm.sh <out-dir> <arm64-binary> <x64-binary>
# Builds <out-dir>/{darwin-arm64,darwin-x64,hometop}, each ready for `npm publish`.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=$1
version=$(node -p "require('$root/npm/hometop/package.json').version")

rm -rf "$out"
mkdir -p "$out"

stage_platform() {
  arch=$1
  binary=$2
  dir="$out/darwin-$arch"
  mkdir -p "$dir/bin"
  sed -e "s/@ARCH@/$arch/g" -e "s/@VERSION@/$version/g" "$root/npm/platform/package.json.tmpl" >"$dir/package.json"
  cp "$binary" "$dir/bin/hometop"
  chmod 755 "$dir/bin/hometop"
}

stage_platform arm64 "$2"
stage_platform x64 "$3"
cp -R "$root/npm/hometop" "$out/hometop"

for dir in "$out"/*; do
  for file in README.md LICENSE NOTICE THIRD_PARTY_NOTICES; do
    cp "$root/$file" "$dir/$file"
  done
done
