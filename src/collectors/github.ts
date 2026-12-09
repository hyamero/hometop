import { mkdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { CommandError, runCommand } from "../core/exec.ts"
import { writeAtomic } from "../core/files.ts"
import { asArray, asNumber, asObject, asString } from "../core/json.ts"
import { dayOffset } from "../core/time.ts"

export type Level = 0 | 1 | 2 | 3 | 4
export type CalendarDay = { date: string; count: number; level: Level }
export type Calendar = { login: string; total: number; days: CalendarDay[] }
export type CalendarStats = { current: number; longest: number; busiest: { date: string; count: number } | null }
export type CachedCalendar = { at: number; calendar: Calendar }

const query =
  "query { viewer { login contributionsCollection { contributionCalendar { totalContributions weeks { contributionDays { date contributionCount contributionLevel } } } } } }"

const levels: Record<string, Level> = {
  NONE: 0,
  FIRST_QUARTILE: 1,
  SECOND_QUARTILE: 2,
  THIRD_QUARTILE: 3,
  FOURTH_QUARTILE: 4,
}

export function parseCalendar(body: unknown): Calendar {
  const viewer = asObject(asObject(asObject(body)?.data)?.viewer)
  const calendar = asObject(asObject(viewer?.contributionsCollection)?.contributionCalendar)
  if (!viewer || !calendar) throw new Error("no contribution calendar in the GitHub response")
  const days = asArray(calendar.weeks).flatMap((week) =>
    asArray(asObject(week)?.contributionDays).map((value): CalendarDay => {
      const day = asObject(value)
      return {
        date: asString(day?.date) ?? "",
        count: asNumber(day?.contributionCount),
        level: levels[asString(day?.contributionLevel) ?? ""] ?? 0,
      }
    }),
  )
  return { login: asString(viewer.login) ?? "", total: asNumber(calendar.totalContributions), days }
}

function currentStreak(days: CalendarDay[], today: string): number {
  const counts = new Map(days.map((day) => [day.date, day.count]))
  let date = (counts.get(today) ?? 0) > 0 ? today : dayOffset(today, -1)
  let streak = 0
  while ((counts.get(date) ?? 0) > 0) {
    streak++
    date = dayOffset(date, -1)
  }
  return streak
}

export function calendarStats(calendar: Calendar, today: string): CalendarStats {
  let longest = 0
  let run = 0
  let busiest: CalendarStats["busiest"] = null
  for (const day of calendar.days) {
    run = day.count > 0 ? run + 1 : 0
    longest = Math.max(longest, run)
    if (day.count > 0 && (!busiest || day.count > busiest.count)) busiest = { date: day.date, count: day.count }
  }
  return { current: currentStreak(calendar.days, today), longest, busiest }
}

function ghFailure(error: unknown): Error {
  if (!(error instanceof CommandError)) return error instanceof Error ? error : new Error(String(error))
  if (error.code === "ENOENT") return new Error("gh not installed")
  if (/gh auth login/.test(error.stderr)) return new Error("gh not signed in (run gh auth login)")
  const firstLine = error.stderr.split("\n").find((line) => line.trim() !== "")
  return new Error(firstLine?.trim() ?? `gh exited with ${error.code}`)
}

export async function fetchCalendar(gh = "gh"): Promise<Calendar> {
  let output: string
  try {
    output = await runCommand(gh, ["api", "graphql", "-f", `query=${query}`])
  } catch (error) {
    throw ghFailure(error)
  }
  return parseCalendar(JSON.parse(output))
}

const cacheFile = "github-v1.json"

export function loadCalendarCache(dir: string): CachedCalendar | null {
  try {
    const value = JSON.parse(readFileSync(join(dir, cacheFile), "utf8")) as CachedCalendar
    return typeof value.at === "number" && Array.isArray(value.calendar?.days) ? value : null
  } catch {
    return null
  }
}

export function saveCalendarCache(dir: string, value: CachedCalendar): void {
  mkdirSync(dir, { recursive: true })
  writeAtomic(join(dir, cacheFile), JSON.stringify(value))
}
