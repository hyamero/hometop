# The README's demo and screenshots, drawn by `hometop --demo` so no real data shows.
# Re-record from the repo root (needs vhs, ffmpeg, gif2webp and the JetBrains Mono font):
#   scripts/record-demo.sh

Output .github/assets/demo.gif

Require target/release/hometop

Set Shell "bash"
Set FontFamily "JetBrains Mono"
Set FontSize 14
Set LineHeight 1.0
Set LetterSpacing 0
Set Width 1040
# Tall enough at 120 columns for the Overview's whole 13-row wallpaper and its proc and servers row.
Set Height 1040
Set Padding 8
Set Margin 0
Set BorderRadius 0
Set Framerate 12
Set TypingSpeed 0
Set CursorBlink false
Set Theme { "name": "hometop", "background": "#000000", "foreground": "#d4d4d4", "cursor": "#000000", "selection": "#333333", "black": "#000000", "red": "#e06c75", "green": "#6cbf84", "yellow": "#e5c07b", "blue": "#7aa2f7", "magenta": "#c678dd", "cyan": "#56b6c2", "white": "#d4d4d4", "brightBlack": "#5c5c5c", "brightRed": "#e06c75", "brightGreen": "#6cbf84", "brightYellow": "#e5c07b", "brightBlue": "#7aa2f7", "brightMagenta": "#c678dd", "brightCyan": "#56b6c2", "brightWhite": "#f2f2f2" }

Hide
Type "clear && COLORTERM=truecolor HOMETOP_NAME=hyamero exec target/release/hometop --demo"
Enter
Sleep 2s
Show

# The Overview, its wallpaper moving.
Sleep 4s
Screenshot .github/assets/overview.png
Sleep 1s

# The Agents tab, walking down the sessions.
Shift+Tab
Sleep 1.5s
Screenshot .github/assets/agents.png
Down
Sleep 900ms
Down
Sleep 900ms
Down
Sleep 900ms
Down
Sleep 1.5s

# The System tab.
Shift+Tab
Sleep 1.5s
Screenshot .github/assets/system.png
Sleep 2.5s

# Back to the Overview.
Shift+Tab
Sleep 3s
