-- hometop's built-in nebula, ported to Luau: gas worked out once per size, panning a pixel at a
-- time, under twinkling stars and a meteor now and then.

local floor, abs, sin, cos, max, min, pi = math.floor, math.abs, math.sin, math.cos, math.max, math.min, math.pi
local band32, rshift, lshift = bit32.band, bit32.rshift, bit32.lshift

local space = { 0x05071a, 0x080b22, 0x0b0e2a }
local gas = { 0x0b0e2a, 0x161437, 0x261a4d, 0x3d1f63, 0x5e2673, 0x8a347f, 0xbb5486, 0xe58a8c, 0xfac7a8 }
local coolGas = { 0x0b0e2a, 0x0f1d3c, 0x14324f, 0x1b4d62, 0x2a6f78 }
local starTints = { 0xffffff, 0xcfe0ff, 0xfff0d0, 0xffd7c2 }
local bayer = { 0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5 }
local pan = 24
local panSeconds = 1800
local meteorEvery = 23
local meteorSeconds = 0.7

local function hash(seed)
  local value = sin(seed * 12.9898 + 78.233) * 43758.5453
  return value - floor(value)
end

local function clamp01(value)
  if value < 0 then
    return 0
  elseif value > 1 then
    return 1
  end
  return value
end

local function smoothstep(value)
  local t = clamp01(value)
  return t * t * (3 - 2 * t)
end

local function noise(x, y, seed)
  local ix, iy = floor(x), floor(y)
  local sx, sy = smoothstep(x - ix), smoothstep(y - iy)
  local s = seed * 74.7
  local a = hash(ix * 157.1 + iy * 311.7 + s)
  local b = hash((ix + 1) * 157.1 + iy * 311.7 + s)
  local c = hash(ix * 157.1 + (iy + 1) * 311.7 + s)
  local d = hash((ix + 1) * 157.1 + (iy + 1) * 311.7 + s)
  return a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
end

local function fbm(x, y, seed)
  return noise(x, y, seed) * 0.65 + noise(x * 2.1 + 5.3, y * 2.1 + 1.7, seed + 1) * 0.35
end

local function round(value)
  return floor(value + 0.5)
end

local function band(tones, value, x, y, spread)
  local threshold = (bayer[band32(y, 3) * 4 + band32(x, 3) + 1] + 0.5) / 16 - 0.5
  local index = round(clamp01(value) * (#tones - 1) + threshold * spread)
  return tones[max(0, min(#tones - 1, index)) + 1]
end

local function mix(from, to, share)
  local s = clamp01(share)
  local function channel(shift)
    local a = band32(rshift(from, shift), 255)
    return lshift(round(a + (band32(rshift(to, shift), 255) - a) * s), shift)
  end
  return channel(16) + channel(8) + channel(0)
end

local function plan(width, height)
  local wide = width + pan
  local sky = table.create(wide * height, 0)
  local scale = 1 / max(28, min(wide, height * 2.4) * 0.38)
  for y = 0, height - 1 do
    for x = 0, wide - 1 do
      local u = x * scale
      local v = y * scale * 1.9
      local warpX = fbm(u * 0.7 + 3.1, v * 0.7, 5) - 0.5
      local warpY = fbm(u * 0.7, v * 0.7 + 8.4, 6) - 0.5
      local river = clamp01(1 - abs(y / height - 0.5 - (x / wide - 0.5) * 0.5 - warpY * 0.9) * 2.4)
      local body = fbm(u + warpX * 2.4, v + warpY * 2.4, 7)
      local strands = 1 - abs(fbm(u * 2.6 + warpX * 4, v * 2.6 + warpY * 4, 9) - 0.5) * 2
      local fine = noise(u * 7 + warpY * 3, v * 7, 17)
      local dust = smoothstep((fbm(u * 2.1 + warpY * 3, v * 2.1, 11) - 0.56) * 6)
      local warm = clamp01((body * river * 1.5 - 0.22) * 1.9 * (0.55 + strands ^ 3 * 0.8) + (fine - 0.5) * 0.12)
        * (1 - dust * 0.9)
      local cool = clamp01((fbm(u * 0.9 + 9, v * 0.9 + warpX * 2, 13) - 0.45) * 1.8 * (0.6 + strands * 0.5))
        * (1 - warm * 1.6)
        * (1 - dust * 0.6)
      local color = band(space, noise(u * 3, v * 3, 2), x, y, 1)
      if cool > 0.05 then
        color = band(coolGas, cool, x, y, 1.2)
      end
      if warm > 0.05 then
        color = band(gas, warm, x, y, 1.2)
      end
      if hash(x * 0.731 + y * 17.13) > 0.992 then
        color = mix(color, 0x9aa4c8, 0.35 + hash(x + y * 3.1) * 0.4)
      end
      sky[y * wide + x + 1] = color
    end
  end
  local stars = {}
  for index = 0, max(3, round(width * height / 160)) - 1 do
    stars[index + 1] = {
      x = floor(hash(index + 0.11) * width),
      y = floor(hash(index + 0.37) * height),
      tint = starTints[floor(hash(index + 0.53) * #starTints) + 1],
      rate = 0.4 + hash(index + 0.71) * 1.6,
      phase = hash(index + 0.89) * pi * 2,
      big = hash(index + 0.97) > 0.93,
    }
  end
  return { width = width, height = height, sky = sky, stars = stars }
end

local arms = { { 1, 0 }, { -1, 0 }, { 0, 1 }, { 0, -1 } }

local function drawStar(canvas, star, seconds)
  local glow = round((0.55 + 0.45 * sin(seconds * star.rate + star.phase)) * 3) / 3
  local under = canvas:get(star.x, star.y)
  canvas:light(star.x, star.y, mix(under, star.tint, 0.35 + glow * 0.65))
  if not star.big then
    return
  end
  local arm = mix(under, star.tint, glow * 0.45)
  for _, step in arms do
    local x, y = star.x + step[1], star.y + step[2]
    canvas:light(x, y, mix(canvas:get(x, y), arm, 0.8))
  end
end

local function drawMeteor(canvas, seconds)
  local turn = floor(seconds / meteorEvery)
  local age = seconds - turn * meteorEvery - hash(turn + 0.3) * (meteorEvery - meteorSeconds)
  if age < 0 or age > meteorSeconds then
    return
  end
  local share = age / meteorSeconds
  local startX = hash(turn + 0.5) * canvas.width * 0.7 + canvas.width * 0.2
  local startY = hash(turn + 0.7) * canvas.height * 0.4
  local length = max(8, canvas.width * 0.18)
  local headX = startX - share * length
  local headY = startY + share * length * 0.35
  for trail = 0, 6 do
    local fade = (1 - trail / 7) * (1 - share * 0.5)
    local px = headX + trail * 1.2
    local py = headY - trail * 0.42
    canvas:light(px, py, mix(canvas:get(px, py), 0xffffff, fade))
  end
end

local layout = nil

return {
  name = "Luau nebula",
  draw = function(canvas, seconds)
    local width, height = canvas.width, canvas.height
    if layout == nil or layout.width ~= width or layout.height ~= height then
      layout = plan(width, height)
    end
    local sky = layout.sky
    local wide = width + pan
    local offset = round((1 - cos(seconds / panSeconds * pi * 2)) / 2 * pan)
    for y = 0, height - 1 do
      local row = y * wide + offset + 1
      for x = 0, width - 1 do
        canvas:light(x, y, sky[row + x])
      end
    end
    for _, star in layout.stars do
      drawStar(canvas, star, seconds)
    end
    drawMeteor(canvas, seconds)
  end,
}
