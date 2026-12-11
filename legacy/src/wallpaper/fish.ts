export const fishKinds = ["koi", "goldfish", "medaka", "turtles", "frogs", "catfish", "ducks", "axolotls", "mixed"] as const
export type FishKind = (typeof fishKinds)[number]

/** `auto` stocks each place with the fish drawn for it. */
export const fishSettings = ["auto", ...fishKinds] as const
export type FishSetting = (typeof fishSettings)[number]
