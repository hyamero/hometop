import type { FishKind } from "../fish.ts"
import { together, type Species } from "../swimmers.ts"
import { axolotls } from "./axolotls.ts"
import { catfish } from "./catfish.ts"
import { ducks } from "./ducks.ts"
import { frogs } from "./frogs.ts"
import { goldfish } from "./goldfish.ts"
import { koi } from "./koi.ts"
import { medaka, medakaShoals } from "./medaka.ts"
import { turtles } from "./turtles.ts"

const mixed: Species = {
  create: (box, stocking) =>
    together([
      turtles.create(box, { ...stocking, count: 1 }),
      koi.create(box, { ...stocking, count: stocking.big ? 3 : 2 }),
      goldfish.create(box, { ...stocking, count: stocking.big ? 2 : 1 }),
      medakaShoals(box, stocking, 1),
    ]),
}

export const species: Record<FishKind, Species> = { koi, goldfish, medaka, turtles, frogs, catfish, ducks, axolotls, mixed }
