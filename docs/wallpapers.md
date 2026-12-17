# Wallpapers

On the Overview, an animated pixel-art scene fills a window across the mac box,
with your greeting and the date over it. Pick one under Options → Wallpaper,
click the wallpaper or press `c` for the next one, or press `5` to hide it.

## Built in

| Scene | |
| --- | --- |
| Sandcastle · beach crew | racing the tide · the crabs run the site |
| Zip · night courier | rides the rain · the noodle sign never quite stays on |
| Orbit dock · spacewalk crew | swinging the last wing into place · sunrise over the rim |
| Smoulder · hoard keeper | fast asleep on the gold · please do not wake the dragon |
| Clockwork · gear crew | oiling the big gears · the pendulum keeps time |
| Bathy · deep diver | walks the trench floor · something else down here has a light |
| Kage · ronin | keeps watch under the big moon · the scarf will not keep still |
| Lava forge · foundry crew | casting beams straight from the flow · cracks pulse |
| Event horizon · dish crew | building a dish to listen to the dark · the disk lights it |
| Big one · assembly line | the small bots finish the big one · its eye flickers on |

Each plays a short loop and looks the same at every hour. Turn **Animate** off
to hold the first frame. A scene from an earlier version that is no longer built
in switches to Sandcastle.

The window keeps the scenes' 87 × 20 pixel shape and grows with the box: 116 by
13 cells at 120 columns. A short terminal gives up the process row to keep it
whole, then crops it from the top. The wallpaper redraws only when its picture
changes, pauses while the menu is open, and slows to one frame a second after
five minutes without input.

## Make your own

A wallpaper is a [Luau](https://luau.org) script saved as
`~/.config/hometop/wallpapers/<name>.luau` (or under `$XDG_CONFIG_HOME`). That
folder is outside the install, so updates never touch it. A script there shows
up under Scene with the id `custom:<name>`.

```sh
hometop wallpaper new dusk        # writes a working starter script and prints its path
hometop wallpaper check dusk      # runs it in hometop's sandbox and times it
hometop wallpaper preview dusk    # draws a frame here; add --png dusk.png for an image
hometop wallpaper set custom:dusk # makes it the wallpaper
```

The script returns a table with a `draw` function, called about eight times a
second, that paints every pixel:

```lua
return {
  name = "Dusk", -- optional: the name in Options; defaults to the file name

  draw = function(canvas, seconds)
    -- canvas.width, canvas.height: pixels; each terminal cell is two pixels tall
    -- canvas:set(x, y, 0xrrggbb), canvas:get(x, y), canvas:fill(0xrrggbb)
    local sway = math.sin(seconds * 0.5) * 0.05
    for y = 0, canvas.height - 1 do
      local t = y / canvas.height + sway
      local red = math.floor(255 * math.min(1, 0.35 + 0.6 * t))
      local blue = math.floor(255 * math.max(0, 0.8 - 0.5 * t))
      for x = 0, canvas.width - 1 do
        canvas:set(x, y, red * 0x10000 + 0x30 * 0x100 + blue)
      end
    end
    canvas:set(canvas.width // 2, canvas.height // 4, 0xffe9a8) -- a star
  end,
}
```

The canvas is up to 58 pixels wide (58 × 13 at 120 columns), as tall as keeps
the window's shape, and widened to fill a wider window. Pixels are square, and
`seconds` counts up from when the wallpaper started.

### Sandbox and limits

Scripts get `math`, `string`, `table` and `bit32`, but no `io`, `os` or
`require`, so they can't read files or run programs. hometop turns a wallpaper
off until you edit it, and its window says why, when it:

- errors,
- takes more than 25 ms a frame on average, or 250 ms in one frame,
- hasn't finished loading after 2 seconds, or
- is over 1 MiB.

`hometop wallpaper check` applies the same limits, so a script that passes it
runs.

### Have an agent write one

Tell your coding agent:

> Run `hometop wallpaper guide` and follow it to make me a hometop wallpaper
> of <describe the scene>.

The guide covers the API, the sandbox, where the file goes and the loop of
`new`, `check` and `preview --png`, so an agent that can read images looks at
what it drew before it says it's done.
