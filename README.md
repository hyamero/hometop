# hometop

A btop-style home dashboard for your terminal. One glance shows how your Mac is
doing, how close you are to the plan limits of the AI coding tools you use, how
many tokens you spent (with the API-equivalent cost), and your GitHub
contribution grid.

```sh
npx hometop
```

## What it shows

- **Overview**: CPU, memory, disk, network and battery; one card per AI tool
  with its limit meters, reset times, and today's and this week's tokens and
  cost; CPU and network graphs; the GitHub contribution grid.
- **System**: per-core CPU, memory breakdown, network history, disks, battery,
  and a process list.
- **AI**: every limit window each tool reports, tokens and cost per model for
  today, 7 days and 30 days, and a 30-day chart by tool.
- **GitHub**: the full year grid, total contributions, current and longest
  streak, and the busiest day.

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

hometop greets you in the header and, when the terminal is tall enough, writes
your name in big pixel letters at the top of the Overview. The name is your
GitHub login (from `gh`), or your macOS username when `gh` isn't signed in. To
use another name:

```sh
HOMETOP_NAME=dale npx hometop
```

## Keys

| Key | Action |
| --- | --- |
| `1`–`4`, `Tab`, `Shift-Tab`, click | Switch tabs |
| `c` / `m` | Sort processes by CPU or memory (System tab) |
| `↑` / `↓` | Scroll processes (System tab) |
| `q`, `Ctrl-C` | Quit |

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

## License

Apache-2.0. Model price data from [LiteLLM](https://github.com/BerriAI/litellm)
(MIT); see `NOTICE`.
