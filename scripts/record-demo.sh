#!/bin/sh
# Records the README's demo and screenshots from `hometop --demo` into .github/assets/.
# Needs vhs, gif2webp (libwebp) and the JetBrains Mono font.
set -eu
cd "$(dirname "$0")/.."

cargo build --release
vhs scripts/demo.tape
gif2webp -m 6 -mt -quiet .github/assets/demo.gif -o .github/assets/demo.webp
ls -lh .github/assets/demo.gif .github/assets/demo.webp \
  .github/assets/overview.png .github/assets/agents.png .github/assets/system.png
