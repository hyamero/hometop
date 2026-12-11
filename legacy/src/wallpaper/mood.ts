export type Mood = { daylight: number; rain: number; warmth: number }
export const moodSettings = ["auto", "day", "night", "rain"] as const
export type MoodSetting = (typeof moodSettings)[number]

const clamp = (value: number) => Math.max(0, Math.min(1, value))
const ramp = (value: number, from: number, to: number) => clamp((value - from) / (to - from))
const dawn = { from: 5, to: 8 }
const dusk = { from: 18, to: 21 }
const fadeMs = 650

/** 0 in light brighter than `from`, rising to 1 in full dark. */
export const darkness = (mood: Mood, from: number) => clamp((from - mood.daylight) / from)

export function clockLight(hour: number): { daylight: number; warmth: number } {
  const daylight = hour < 12 ? ramp(hour, dawn.from, dawn.to) : 1 - ramp(hour, dusk.from, dusk.to)
  return { daylight, warmth: 1 - Math.abs(daylight * 2 - 1) }
}

export function targetMood(setting: MoodSetting, date: Date): Mood {
  if (setting === "day") return { daylight: 1, rain: 0, warmth: 0 }
  if (setting === "night") return { daylight: 0, rain: 0, warmth: 0 }
  const light = clockLight(date.getHours() + date.getMinutes() / 60)
  return { ...light, rain: setting === "rain" ? 1 : 0 }
}

export function easeMood(current: Mood, target: Mood, deltaMs: number): Mood {
  const share = 1 - Math.exp(-Math.max(0, deltaMs) / fadeMs)
  const step = (from: number, to: number) => from + (to - from) * share
  return { daylight: step(current.daylight, target.daylight), rain: step(current.rain, target.rain), warmth: step(current.warmth, target.warmth) }
}

export function moodName(setting: MoodSetting, mood: Mood, hour: number, weather: "rain" | "snow" = "rain"): string {
  if (setting === "rain") return weather
  if (setting !== "auto") return setting
  if (mood.daylight >= 0.75) return "auto · day"
  if (mood.daylight <= 0.25) return "auto · night"
  return hour < 12 ? "auto · dawn" : "auto · dusk"
}
