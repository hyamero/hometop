# hometop

A btop-style home dashboard for your terminal. One glance shows how your Mac is
doing, how close you are to the plan limits of the AI coding tools you use, how
many tokens you spent (with the API-equivalent cost), and your GitHub
contribution grid.

```sh
npx hometop
```

## What it shows

Each tab is a set of boxes. Every box has a number in its title; press that
number to hide the box, and its neighbours grow into the space. The bar at the
bottom lists every box on the tab, so you can see what you hid (struck through)
and which key brings it back. A box marked `⋯` has no room at this terminal
size.

- **Overview**: `¹mac` (CPU, GPU, memory, network and disk, with temperatures),
  `²ai` (each tool's limit meters and resets), `³tokens` (tokens per day), and
  `⁴github` (the contribution grid and streak).
- **System**: `¹cpu` (history and every core), `²mem`, `³net`, `⁴disks`, and
  `⁵proc` (the process list).
- **AI**: `¹limits` (every window each tool reports), `²chart` (30 days of
  tokens by tool), and `³models` (tokens and cost per model).

AI tools appear when hometop finds them:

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

- macOS
- Node.js 24 or newer
- Optional: `claude`, `codex`, `opencode`, `gemini`, and `gh` (signed in) for
  the panels that use them. Each panel works on its own; a missing tool only
  hides or quiets its own panel.

## Make it yours

hometop greets you in the header and, when the terminal is wide enough, writes
your name in big pixel letters in the Overview's `mac` box. The name is your
GitHub login (from `gh`), or your macOS username when `gh` isn't signed in. To
use another name:

```sh
HOMETOP_NAME=dale npx hometop
```

## Keys

| Key | Action |
| --- | --- |
| `Tab`, `Shift-Tab`, click | Switch tabs |
| `o` / `s` / `a` | Open Overview, System or AI |
| `1`–`5` | Hide or show a box |
| `m`, `Esc` | Open the menu |
| `?`, `h` | Help |
| `←` / `→` | Change the process sort (System tab) |
| `↑` / `↓` | Scroll processes (System tab) |
| `q`, `Ctrl-C` | Quit |

Charts and contribution days show details when you hover them.

## Menu and settings

The menu (`m`) has Options, Help and Quit. Options lets you untick AI tools you
don't want to see: an unticked tool disappears from every tab and hometop stops
checking its limits. You can also turn temperatures on or off and set how often
system stats refresh (1, 2 or 5 seconds).

Settings and hidden boxes are saved to `~/.config/hometop/config.json` (or
`$XDG_CONFIG_HOME/hometop/config.json`).

## Temperatures

hometop shows CPU, SSD and battery temperatures when the Xcode command-line
tools are installed (`xcode-select --install`). It reads them with a small
Swift helper (`helpers/temps.swift`) that asks macOS's sensor service, with no
`sudo`. Without the command-line tools the temperatures stay hidden, and
hometop never starts the helper.

## Privacy

hometop only asks the CLIs you are already signed in to (`claude`, `codex`,
`gh`) for your limits, and reads the usage logs those tools keep on your
machine. It never reads credentials or tokens, and it makes no model requests.
Its own cache lives in `~/.cache/hometop`.

## Development

```sh
npm install
npm run dev         # run from source
npm test            # tests and layout snapshots
npm run typecheck
npm run build:js    # compile to dist/ for npm
```

`npm run update-prices` regenerates `src/prices.ts` from LiteLLM.

## Credits

hometop's look takes its inspiration from [btop](https://github.com/aristocratos/btop)
by aristocratos (Apache-2.0): numbered boxes with hotkeys in their titles,
braille graphs, and a menu. hometop is a separate TypeScript program and
contains no btop code.

## License

Apache-2.0. Model price data from [LiteLLM](https://github.com/BerriAI/litellm)
(MIT); see `NOTICE`.
