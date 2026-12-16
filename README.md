# hometop

A home dashboard for your terminal. One glance shows how your machine is
doing, what your coding agents are up to, how close you are to the plan limits
of the AI coding tools you use, how many tokens you spent (with the
API-equivalent cost), and your GitHub contribution grid.

![hometop moving through its Overview, Agents and System tabs](.github/assets/demo.webp)

```sh
npx hometop
```

To look around first, `npx hometop --demo` runs every tab on made-up data. It
reads nothing from your machine but `HOMETOP_NAME`, saves nothing, and its
actions do nothing.

## What it shows

Each tab is a set of boxes. Every box has a number in its title; press that
number to hide the box, and its neighbours grow into the space. The bar at the
bottom lists every box on the tab, so you can see what you hid (struck through)
and which key brings it back. A box marked `⋯` has no room at this terminal
size.

### Overview

`¹mac` (the wallpaper across the box, with CPU, GPU, memory and disk meters
side by side under it, then the network, today's streak and tokens, and
temperatures), `²agents` (the sessions that need you first, then each tool's
limit meters), `³tokens` (tokens per day, as tall as the agents box),
`⁴github` (the contribution grid, with today, the week, streaks and the busiest
day beside it when there's room), `⁶proc` (the process list) and `⁷servers`
(the dev servers listening and the git worktrees, with which agent started or
works in each). `⁵` hides the wallpaper. A short terminal gives up the process
and servers row first, then crops the wallpaper.

![The Overview tab](.github/assets/overview.png)

### Agents

`¹agents` (every running session, grouped by whether it needs you, looks stuck
or is working, with how full its context is, and the picked row's folder,
branch and actions under the table), `²limits` (every window each tool
reports), `³servers` (local dev servers, with the stale ones whose agent ended
or that were left orphaned), `⁴worktrees` (git worktrees by disk size, marked
when they have uncommitted changes, are merged, locked, missing or in use), and
`⁵history` (30 days of tokens and cost per model). It's inspired by
[abtop](https://github.com/graykode/abtop).

![The Agents tab](.github/assets/agents.png)

### System

`¹cpu` (history and every core), `²gpu`, `³mem`, `⁴disks` (space and io for each
volume, with the SSD and battery readings), `⁵proc` (the process list) and `⁶net`.
It's inspired by [btop](https://github.com/aristocratos/btop).

![The System tab](.github/assets/system.png)

### AI tools

Each tool appears when hometop finds it:

| Tool | Plan limits | Token usage |
| --- | --- | --- |
| Claude Code | yes | `~/.claude/projects` |
| Codex | yes | `~/.codex/sessions` |
| OpenCode | — | its local database |
| Gemini CLI | — | `~/.gemini/tmp` |
| GitHub Copilot | yes, via `gh` | — |

Cost is always API-equivalent, computed from LiteLLM's public price table. It
is what the tokens would cost on the API, not what your subscription costs.

## Requirements

- macOS (Apple silicon or Intel) or Linux (arm64 or x64). The Linux build is
  one static binary for any distribution; it doesn't show GPU, power or memory
  pressure readings yet, and its Overview box is `linux` rather than `mac`
- Node.js 18 or newer, only for `npx hometop`; hometop itself is a single native
  program
- Optional: `claude`, `codex`, `opencode`, `gemini`, and `gh` (signed in) for
  the panels that use them. Each panel works on its own; a missing tool only
  hides or quiets its own panel.

## Make it yours

hometop greets you by name, over the wallpaper in the Overview's `mac` box and
in the header on the other tabs. The name is your GitHub login (from `gh`), or
your username when `gh` isn't signed in. To use another name:

```sh
HOMETOP_NAME=dale npx hometop
```

## Keys

| Key | Action |
| --- | --- |
| `Tab`, `Shift-Tab`, click | Switch tabs |
| `o` / `s` / `a` | Open Overview, System or Agents |
| `1`–`7` | Hide or show a box, the wallpaper included |
| `m`, `Esc` | Open the menu |
| `?`, `h` | Help |
| `c` / `d` | Next wallpaper scene / mood |
| click the wallpaper | Next wallpaper scene |
| `←` / `→` | Change the process sort (Overview and System tabs) |
| `↑` / `↓` | Select a process (Overview and System tabs) |
| `r` | Reverse the process order (Overview and System tabs) |
| `↑` / `↓`, `j` / `k`, `Home` / `End` | Select an agent, server or worktree (Agents tab) |
| `Enter` | Jump to the picked agent's terminal: its tmux or Rex pane, or its Terminal or iTerm2 tab (Agents tab) |
| `f` / `c` | Open or copy the picked row's folder (Agents tab) |
| `x` | Stop the picked dev server or remove the picked worktree; press `x` again to confirm, `Esc` to cancel (Agents tab) |
| `q`, `Ctrl-C` | Quit |

Charts and contribution days show details when you hover them.

## Menu and settings

The menu (`m`) has Options, Help and Quit. Options lets you untick AI tools you
don't want to see: an unticked tool disappears from every tab and hometop stops
checking its limits. You can also turn temperatures on or off, set how often
system stats refresh (1, 2 or 5 seconds), and pick the wallpaper and its mood.

Settings and hidden boxes are saved to `~/.config/hometop/config.json` (or
`$XDG_CONFIG_HOME/hometop/config.json`).

## Wallpaper

On the Overview, an animated pixel scene fills a window across the mac box,
above the meters, with your greeting and the date over it. Its bottom sinks
into the box, so the meters sit on it with no edge. The window spans the box
and grows taller with it, 116 by 13 at 120 columns. From 87 columns every
scene paints half again the detail instead of only widening its pixels, and
from 130 columns half again more; narrower, it widens them and keeps its
bottom. On a shorter terminal it is
cropped, and when even a few rows won't fit it steps
aside. On a terminal too narrow for the meters side by side, they stack under
the window. Box 5 hides it. Pick it under
Options → Wallpaper:

- **Scene:** Koi pond, Orbit, Ringed giant, Robot works, Launch pad, Lava
  world, Spore forest, Storm giant, Black hole, None, or one of your own. Each
  has a day and a night: two koi circling under the lily pads while a stone
  lantern glows at night, sunrise over a planet's limb, robots building a
  girder frame on a red planet, a rocket climbing off its pad, glowing
  mushrooms, a spiral galaxy wheeling behind a storm giant, a disk sweeping
  into a black hole, and so on. A scene from an earlier version that is no
  longer built in switches to the koi pond.
- **Mood:** Auto shows day or night by your clock. Day and Night hold one.

The wallpaper pauses while the menu is open and slows to one frame a second
after five minutes without input.

### Make your own

A wallpaper is a [Luau](https://luau.org) script in
`~/.config/hometop/wallpapers/` (or `$XDG_CONFIG_HOME/hometop/wallpapers/`),
saved with the `.luau` extension. It paints the same 58 × 16 pixel canvas as
the built-in scenes, scaled up with them in a wider window, and shows up under
Scene the next time you open
Options. Files with other extensions, `.js` included, are ignored.

The script returns a table:

```lua
return {
  name = "Dusk", -- optional: the name in Options

  -- Called about eight times a second. Paint every pixel, in daylight colours:
  -- hometop darkens them for night afterwards.
  draw = function(canvas, seconds, mood)
    -- canvas.width, canvas.height: pixels; each terminal cell is two pixels tall
    -- canvas:set(x, y, 0xrrggbb), canvas:get(x, y), canvas:fill(0xrrggbb)
    -- canvas:light(x, y, 0xrrggbb): a pixel that glows, so night leaves it bright
    -- mood.daylight, mood.warmth: 0 to 1, for scenes that react to them
    local sway = math.sin(seconds * 0.5) * 0.05
    for y = 0, canvas.height - 1 do
      local t = y / canvas.height + sway
      local red = math.floor(255 * math.min(1, 0.2 + 0.6 * t + 0.3 * mood.warmth))
      local blue = math.floor(255 * math.max(0, 0.8 - 0.5 * t))
      for x = 0, canvas.width - 1 do
        canvas:set(x, y, red * 0x10000 + 0x30 * 0x100 + blue)
      end
    end
    canvas:light(canvas.width // 2, canvas.height // 4, 0xffe9a8) -- a star that stays bright at night
  end,
}
```

Only `draw` is required. `name` defaults to the file name without its
extension. Colours are numbers like `0xff6a3d`, pixels are square, and
`seconds` counts up from when the wallpaper started.

Scripts run in a sandbox: `math`, `string`, `table` and `bit32` are there, but
no `io`, `os` or `require`, so a script can't read files or run programs.
A wallpaper that errors, takes more than 25 ms a frame on average, or 250 ms in
a single frame is turned off until you edit the file, and its window says why. A
script that hasn't finished loading after 2 seconds is skipped, as is one over
1 MiB.

To have an agent write one, give it this prompt:

> Write a hometop wallpaper: one Luau script saved as
> `~/.config/hometop/wallpapers/<name>.luau` that returns a table
> `{ name = "...", draw = function(canvas, seconds, mood) ... end }`
> where `name` is optional. `canvas` has `width` and `height`
> fields and the methods `canvas:set(x, y, color)`, `canvas:get(x, y)`,
> `canvas:fill(color)` and `canvas:light(x, y, color)`; colours are `0xrrggbb`
> numbers and pixels are square (a terminal cell is two pixels tall). `mood`
> has `daylight` and `warmth`, each 0 to 1. Paint every pixel each
> call, in daylight colours, and animate from `seconds`. Only `math`, `string`,
> `table` and `bit32` exist: no `io`, `os` or `require`. Keep each call under
> 5 ms for the 58 × 16 canvas: no allocation in the pixel loops. The scene is:
> <describe it>.

## Temperatures

hometop shows CPU, SSD and battery temperatures. It reads them from macOS's
sensor service, or Linux's hwmon, with no `sudo` and nothing to install. When a
machine reports no sensors, the temperatures stay hidden. You can also turn them off under
Options.

## Privacy

hometop only asks the CLIs you are already signed in to (`claude`, `codex`,
`gh`) for your limits, and reads the usage logs those tools keep on your
machine. It never reads credentials or tokens, and it makes no model requests.
On the Agents tab it lists your own processes' listening ports without any
helper program, and asks `git` about worktrees read-only, with optional locks
off and the repo's own hooks, fsmonitor and fetches disabled. It stops a dev
server or removes a worktree only when you press `x` twice. A worktree is
removed with plain `git worktree remove`, never `--force`, and hometop refuses
when it is locked, detached, in use by an agent or server, or has uncommitted
changes.
Its own cache lives in `~/.cache/hometop`.

## Development

```sh
cargo build && target/debug/hometop   # run from source
cargo test                   # tests, including the 0.1.0 golden fixtures
cargo clippy --all-targets -- -D warnings
python3 -I scripts/bench.py out.json -- target/release/hometop   # CPU, memory and startup
scripts/record-demo.sh       # re-record the README's demo and screenshots from --demo
```

`.cargo/config.toml` sets `TZ=UTC` for every cargo command, overriding your
own `TZ`, because the golden fixtures were recorded in UTC and the tests run in
parallel threads that must not change the environment. `cargo run` therefore
shows a UTC clock; run the built binary, as above, to see your own.

`cargo xtask update-prices` regenerates `data/prices.json` from LiteLLM.
After adding or updating a dependency, run
`cargo about generate about.hbs -o THIRD_PARTY_NOTICES` (install with
`cargo install cargo-about --locked --features cli`); a test fails while that
file is out of date.

## License

Apache-2.0. Model price data from [LiteLLM](https://github.com/BerriAI/litellm)
(MIT). See `NOTICE`, and `THIRD_PARTY_NOTICES` for the licences of the crates
built into the binary.
