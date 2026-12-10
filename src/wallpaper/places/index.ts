import type { Scene } from "../scenes.ts"
import { createPond, type Pond } from "../pond.ts"
import { lily } from "./lily.ts"
import { maple } from "./maple.ts"
import { createMarble } from "./marble.ts"
import { createMeadow } from "./meadow.ts"
import { createNebula } from "./nebula.ts"
import { createRidgeline } from "./ridgeline.ts"
import { shallows } from "./shallows.ts"

/** Every built-in scene in the order c steps through them, the first being the default. */
export function createScenes(): { scenes: Scene[]; ponds: Pond[] } {
  const ponds = [createPond(lily), createPond(shallows), createPond(maple)]
  return { scenes: [createNebula(), createRidgeline(), createMeadow(), createMarble(), ...ponds], ponds }
}
