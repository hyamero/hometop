export type Owner = { override: string | null; account: string }

export function greeting(now: number): string {
  const hour = new Date(now).getHours()
  if (hour >= 5 && hour < 12) return "good morning"
  if (hour >= 12 && hour < 18) return "good afternoon"
  if (hour >= 18 && hour < 23) return "good evening"
  return "good night"
}

export function displayName(owner: Owner, githubLogin: string | null): string | null {
  const override = owner.override?.trim()
  return override || githubLogin || owner.account || null
}
