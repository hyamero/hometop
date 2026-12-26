<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg">
  <img alt="hometop" src=".github/assets/logo-light.svg" width="360">
</picture>

A home dashboard for your terminal: how your machine is doing, what your coding
agents are up to, how close you are to their plan limits, the tokens you spent,
and your GitHub contribution grid, at a glance.

![hometop moving through its Overview, Agents and System tabs](.github/assets/demo.webp)

```sh
npx hometop          # or: npm install -g hometop
npx hometop --demo   # look around on made-up data first
```

Runs on macOS (Apple silicon or Intel), Linux (arm64 or x64, one static
binary; no GPU, power or memory-pressure readings there yet) and Windows
(arm64 or x64; Windows Terminal recommended). Install is the same on all three.
`npx` needs Node.js 18 or newer; hometop itself is a native program.

On Windows hometop doesn't show:

- temperatures, fans, load, memory pressure or swap rate
- the GPU's clock, power or core count (its load shows: the busiest GPU's)
- ctrl+z (suspend) or `Enter` jumping to an agent's pane or tab
- Codex sessions that were resumed (`codex resume`) or started before yesterday;
  two Codex sessions in one folder may swap details
- "open folder" for a folder whose name has a comma or is a Windows shell folder (`name.{...}`)

Docker and WSL servers are listed but can't be stopped here; stop them in Docker or WSL.
Pasting into hometop on Windows types the pasted text as keys, so a pasted `q` quits.

## Tabs

Every box has a number in its title: press it to hide the box, and its
neighbours grow into the space. The bottom bar shows what's hidden.

**Overview**: an animated wallpaper with your greeting over it, machine meters
and temperatures, the agents that need you, plan limits, tokens per day, the
GitHub grid, and the process and dev server lists when there's room.

![The Overview tab](.github/assets/overview.png)

**Agents**: every running session, grouped by whether it needs you, looks stuck
or is working, with its context use. Under them: plan limits, local dev
servers, git worktrees, and 30 days of tokens and cost per model. Inspired by
[abtop](https://github.com/graykode/abtop).

![The Agents tab](.github/assets/agents.png)

**System**: CPU, GPU, memory, disks, processes and network. Inspired by
[btop](https://github.com/aristocratos/btop).

![The System tab](.github/assets/system.png)

## AI tools

Each tool appears when hometop finds it. Cost is API-equivalent, from
LiteLLM's public price table, not what your subscription costs.

| Tool | Plan limits | Token usage |
| --- | --- | --- |
| Claude Code | yes | `~/.claude/projects` |
| Codex | yes | `~/.codex/sessions` |
| OpenCode | — | its local database |
| Gemini CLI | — | `~/.gemini/tmp` |
| GitHub Copilot | yes, via `gh` | — |

## Keys

| Key | Action |
| --- | --- |
| `Tab`, `Shift-Tab`, `o` / `s` / `a` | Switch tabs |
| `1`–`7` | Hide or show a box |
| `c`, click the wallpaper | Next wallpaper |
| `↑` / `↓`, `←` / `→`, `r` | Select, sort and reverse processes |
| `Enter` | Jump to the picked agent's tmux or Rex pane, or Terminal or iTerm2 tab |
| `x` `x` | Stop the picked dev server or remove the picked worktree |
| `m`, `?` | Menu, help with every key |
| `q` | Quit |

The menu's Options pick which AI tools show, the wallpaper, temperatures and the
refresh rate. Settings are saved to `~/.config/hometop/config.json`. hometop
greets you by your GitHub login or username; set `HOMETOP_NAME` to change it.

## Wallpapers

Ten drawn scenes ship built in, and you can write your own in
[Luau](https://luau.org). Your scripts live in `~/.config/hometop/wallpapers/`,
so updates never touch them. To have your agent make one:

> Run `hometop wallpaper guide` and follow it to make me a hometop wallpaper
> of <describe the scene>.

The scenes, the script API and its limits are in
[docs/wallpapers.md](docs/wallpapers.md).

## Command line

| Command | What it does |
| --- | --- |
| `hometop` | Open the dashboard |
| `hometop --demo` | Open it on made-up data |
| `hometop -v`, `-h` | Print the version, or every command |
| `hometop config path` | Print where settings are saved |
| `hometop wallpaper list [--json]` | List the wallpapers and which one shows |
| `hometop wallpaper new\|check\|preview\|set <name>` | Start, test, draw or pick a wallpaper |
| `hometop wallpaper guide` | Print the brief for writing one |

Every command but the dashboard prints and exits, so it works from scripts and
agents.

## Privacy

- hometop asks only the CLIs you're signed in to (`claude`, `codex`, `gh`) for
  your limits, and reads the usage logs those tools keep on your machine.
- It never reads credentials or tokens, and makes no model requests.
- It asks `git` about worktrees read-only. It stops a server or removes a
  worktree only when you press `x` twice, and never with `--force`.
- Its cache lives in `~/.cache/hometop`. `--demo` reads nothing of yours.

## Contributing

Bug reports, ideas and pull requests are welcome: see
[CONTRIBUTING.md](CONTRIBUTING.md). Report security issues privately, as
[SECURITY.md](SECURITY.md) explains.

## License

[Apache-2.0](LICENSE). Model price data from
[LiteLLM](https://github.com/BerriAI/litellm) (MIT). See `NOTICE` and
`THIRD_PARTY_NOTICES` for the crates built into the binary.
