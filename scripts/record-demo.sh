#!/bin/sh
# Records the README's demo and screenshots from `hometop --demo` into .github/assets/.
# Needs vhs, ffmpeg, gif2webp (libwebp) and the JetBrains Mono font.
set -eu
cd "$(dirname "$0")/.."

assets=.github/assets
fade=0.8

cargo build --release
vhs scripts/demo.tape

# The recording's end fades into its opening, so the loop has no seam: the first `fade` seconds
# are cut and laid over the last ones.
raw=$(mktemp -d)
trap 'rm -rf "$raw"' EXIT
mv "$assets/demo.gif" "$raw/demo.gif"
duration=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$raw/demo.gif")
offset=$(echo "$duration - 2 * $fade" | bc)
ffmpeg -y -loglevel error -i "$raw/demo.gif" -filter_complex "
  [0]fps=12,split=2[a][b];
  [a]trim=start=$fade,setpts=PTS-STARTPTS[body];
  [b]trim=end=$fade,setpts=PTS-STARTPTS[head];
  [body][head]xfade=transition=fade:duration=$fade:offset=$offset,split[x][y];
  [x]palettegen=max_colors=256:stats_mode=full[palette];
  [y][palette]paletteuse=dither=none" -loop 0 "$assets/demo.gif"
gif2webp -m 6 -mt -quiet "$assets/demo.gif" -o "$assets/demo.webp"

ls -lh "$assets/demo.gif" "$assets/demo.webp" \
  "$assets/overview.png" "$assets/agents.png" "$assets/system.png"
