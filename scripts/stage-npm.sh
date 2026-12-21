#!/bin/sh
# Usage: stage-npm.sh <out-dir> <os>-<arch>=<binary>...
# Builds <out-dir>/<os>-<arch> for each binary given (os darwin, linux or win32, arch arm64 or x64) and
# <out-dir>/hometop, each ready for `npm publish`.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=$1
shift
version=$(cd "$root/npm/hometop" && node -p "require('./package.json').version")

rm -rf "$out"
mkdir -p "$out"

stage_platform() {
  platform=${1%%=*}
  binary=${1#*=}
  os=${platform%-*}
  arch=${platform#*-}
  case $os in darwin) os_name=macOS ;; linux) os_name=Linux ;; win32) os_name=Windows ;; *) os_name= ;; esac
  case $arch in arm64 | x64) ;; *) os_name= ;; esac
  if [ -z "$os_name" ] || [ "$binary" = "$1" ]; then
    echo "stage-npm.sh: expected darwin|linux|win32-arm64|x64=<binary>, got $1" >&2
    exit 2
  fi
  dir="$out/$platform"
  mkdir -p "$dir/bin"
  case $os in win32) bin=bin/hometop.exe ;; *) bin=bin/hometop ;; esac
  sed -e "s#@BIN@#$bin#g" -e "s/@OS@/$os/g" -e "s/@OSNAME@/$os_name/g" -e "s/@ARCH@/$arch/g" -e "s/@VERSION@/$version/g" \
    "$root/npm/platform/package.json.tmpl" >"$dir/package.json"
  cp "$binary" "$dir/$bin"
  chmod 755 "$dir/$bin"
}

for pair in "$@"; do
  stage_platform "$pair"
done
cp -R "$root/npm/hometop" "$out/hometop"

raw=https://raw.githubusercontent.com/hyamero/hometop/main
blob=https://github.com/hyamero/hometop/blob/main
for dir in "$out"/*; do
  for file in LICENSE NOTICE THIRD_PARTY_NOTICES; do
    cp "$root/$file" "$dir/$file"
  done
  # npmjs.com can't resolve repo-relative images or links, so point them at main.
  sed -E -e "s#(\]\(|\")\.github/assets/#\1$raw/.github/assets/#g" \
    -e "s#\]\(([A-Za-z][A-Za-z/_.-]*\.md|LICENSE)\)#]($blob/\1)#g" \
    "$root/README.md" >"$dir/README.md"
done
