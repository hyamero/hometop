-- {{name}}: a hometop wallpaper, a sunset over the sea. Make it your own, then run
--   hometop wallpaper check {{name}}
--   hometop wallpaper preview {{name}} --png {{name}}.png
-- `hometop wallpaper guide` explains the whole API.

local floor, sin, abs, min, max = math.floor, math.sin, math.abs, math.min, math.max

-- Blends 0xrrggbb colours: t = 0 gives a, t = 1 gives b.
local function mix(a, b, t)
  local ar, ag, ab = a // 0x10000, a // 0x100 % 0x100, a % 0x100
  local br, bg, bb = b // 0x10000, b // 0x100 % 0x100, b % 0x100
  return floor(ar + (br - ar) * t) * 0x10000 + floor(ag + (bg - ag) * t) * 0x100 + floor(ab + (bb - ab) * t)
end

local zenith, glow, deep, sun, foam, star = 0x161d3d, 0xe98a5b, 0x0d1d33, 0xffd79a, 0x86aac2, 0xdfe6ff

-- A fixed pseudo-random number in [0, 1) for each pixel.
local function hash(x, y)
  local h = sin(x * 12.9898 + y * 78.233) * 43758.5453
  return h - floor(h)
end

return {
  name = "{{name}}",

  -- Called about eight times a second; paint every pixel each time.
  draw = function(canvas, seconds)
    local width, height = canvas.width, canvas.height
    local horizon = floor(height * 0.62)
    local sunX, sunY, radius = width * 0.62, horizon - 0.5, 3.6
    for y = 0, height - 1 do
      for x = 0, width - 1 do
        local color
        local dx, dy = x + 0.5 - sunX, y + 0.5 - sunY
        if y < horizon then
          color = mix(zenith, glow, (y / horizon) ^ 1.8)
          local near = dx * dx + dy * dy
          if near <= radius * radius then
            color = sun
          else
            color = mix(color, glow, min(0.5, 6 / near))
            local twinkle = hash(x, y)
            if y < horizon * 0.5 and twinkle > 0.97 then
              color = mix(color, star, 0.35 + 0.35 * sin(seconds * 1.3 + twinkle * 40))
            end
          end
        else
          local depth = (y - horizon + 1) / (height - horizon)
          color = mix(glow, deep, min(1, 0.5 + depth * 0.5))
          local ripple = sin(x * 0.8 + sin(y * 1.7 + seconds * 0.6) * 2 - seconds * 1.1)
          if abs(dx) < radius * (1 - depth * 0.6) and ripple > -0.3 then
            color = mix(color, sun, 0.6 * (1 - depth * 0.7))
          elseif ripple * sin(x * 0.37 - y * 1.1 + seconds * 0.4) > 0.7 then
            color = mix(color, foam, 0.45)
          end
        end
        canvas:set(x, y, max(0, color))
      end
    end
  end,
}
