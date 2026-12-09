import { createPond, type Pond } from "../pond.ts"
import { frozen } from "./frozen.ts"
import { garden } from "./garden.ts"
import { lanterns } from "./lanterns.ts"
import { lily } from "./lily.ts"
import { maple } from "./maple.ts"
import { shallows } from "./shallows.ts"
import { stream } from "./stream.ts"
import { zen } from "./zen.ts"

export function createPonds(): Pond[] {
  return [createPond(lily), createPond(garden), createPond(shallows), createPond(maple), createPond(lanterns), createPond(frozen), createPond(stream), createPond(zen)]
}
