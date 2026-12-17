# Writing a hometop wallpaper

hometop's Overview shows an animated pixel-art wallpaper with the user's greeting
over it. Anyone can add their own: a wallpaper is one Luau script that paints a
small canvas a few times a second. This guide is everything you need to write
one, check it and look at it without opening the dashboard.

## Where it goes, and why it lasts

Save it as `{{dir}}/<name>.luau`.

That folder belongs to the user, not to the install. Updating hometop (npm,
a new binary, anything) never touches it, so a wallpaper written once keeps
working across updates. Files with other extensions are ignored. The script
shows up in hometop under Options → Wallpaper → Scene with the id
`custom:<name>`.

## The loop

1. `hometop wallpaper new <name>` writes a working starter script and prints its path.
2. Edit the script.
3. `hometop wallpaper check <name>` loads it in hometop's own sandbox, draws a
   few seconds of frames, times them against the limits below and exits
   non-zero with the reason when hometop would stop it. Fix it until it passes.
4. `hometop wallpaper preview <name> --png /tmp/<name>.png --at 2` draws the
   frame at 2 seconds into an image. Open the image and look at it. Preview a
   few times (`--at 0`, `--at 3.5`, ...) to see the motion. Without `--png` it
   prints the frame as truecolor half blocks. `--width` sets the window's
   width in terminal columns (116, a 120-column terminal, by default).
5. `hometop wallpaper set custom:<name>` makes it the wallpaper. hometop picks
   it up the next time it starts. Tell the user to restart an open hometop:
   changing an option there saves its own pick over yours.

Don't tell the user it's done until `check` passes and you've looked at a preview.
`hometop wallpaper list` shows every wallpaper and why a script won't load.

## The script

The script returns a table:

```lua
return {
  name = "Dusk", -- optional: the name in Options; defaults to the file name

  -- Called about eight times a second. Paint every pixel.
  draw = function(canvas, seconds)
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

- `draw(canvas, seconds)` is the only required field. `seconds` counts up from
  when the wallpaper started. It stays at 0 when the user turns the animation
  off, so frame 0 should look good on its own.
- `canvas.width` and `canvas.height` are its size in pixels. In a 120-column
  terminal it is 58×13; the width is at most 58 and the height follows the
  window's shape, so a resized terminal gives another size. Read both on every
  call and never assume them. hometop widens each pixel to fill the window.
- `canvas:set(x, y, color)` paints a pixel. Coordinates are floored, and pixels
  off the canvas are ignored. `canvas:get(x, y)` reads one (0 off the canvas).
  `canvas:fill(color)` paints them all. Call these with a colon.
- Colours are numbers like `0xff6a3d` (`0xrrggbb`); higher bits are dropped.
- Pixels are square. Each terminal cell shows two, one above the other.
- The canvas keeps its pixels between calls, so paint every pixel on every call.
- The greeting and the date sit over the top-left corner. hometop darkens the
  pixels behind each letter until it reads, so a calm, darker top-left keeps
  the picture intact.
- Locals at the script's top level persist between calls: precompute there or
  on the first call, and redo it when the canvas size changes.

## The sandbox

Scripts are Luau with only `math`, `string`, `table` and `bit32`. There is no
`io`, `os`, `require`, `loadstring`, `debug`, `coroutine`, `utf8` or `buffer`,
so a script can't read files, run programs or reach the network. `print` does
nothing. The libraries are read-only.

## The limits

hometop turns a wallpaper off, and shows why in its window, when it:

- raises an error,
- averages over 25 ms a frame across 30 frames,
- takes over 250 ms in a single frame, or
- uses over 64 MiB of memory.

It stays off until its file changes. A script that hasn't finished loading
after 2 s is skipped, as is one over 1 MiB.

Aim for under 5 ms a frame so it stays light on slower machines: keep
`math.sin` and friends in locals, work out what you can once per size, and
make no tables, strings or closures inside the pixel loops.

## Making it look good

- Pixel art at this size reads best with a few strong shapes and a small
  palette. Keep detail to the scale of single pixels.
- Calm, slow motion suits a dashboard: drift, twinkle and sway rather than
  flashing. Use periodic functions of `seconds` so the motion loops.
- Dark-to-mid tones keep the greeting readable over the picture.
- Check the frame at 0 s, and a frame at a narrow width (`--width 60`).
