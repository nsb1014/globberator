# Reshape a whole region

A cage moves skin, attached features, joints and feet together, unlike [sculpting](sculpting.md).

```json
"cages": {
  "muzzle": {
    "box": [[-0.2, 0.85, 0.45], [0.2, 1.35, 0.86]],
    "grid": [2, 2, 4],
    "points": [
      {"z": 3, "by": [0, -0.04, 0.15], "scale": [0.8, 0.8, 1]},
      {"z": 2, "by": [0, -0.01, 0.06]}
    ],
    "falloff": 0.35
  }
}
```

This narrows the muzzle, moves its last layer 0.15 forward, 0.04 down, and moves the preceding layer 0.06 forward, 0.01 down.

## Write a cage

- **`box`** is two opposite corners, in the frame's axes.
- **`frame`** is a `joint`, a `station` or a `socket`, as in
  [sculpting](sculpting.md#frames-and-masks). A station's z runs along the trunk, so on a
  raised neck it points up. Without a frame, the box is in the recipe's own coordinates.
- **`grid`** is how many points there are on x, y and z, 2 to 8 each. The default is
  `[2, 2, 2]`, the corners. Add points along the side where the change should vary.
- **`points`** is a list of moves. `x`, `y` and `z` pick layers: `0` is the low side, `-1`
  the high side, and a list picks several. An axis left out means all its layers. Each row can have:
  - `by`: a distance `[x, y, z]`.
  - `scale`: a number or `[x, y, z]`, about the middle of the picked points.
  - `turn`: degrees about x, then y, then z, about the same middle. To turn a whole head,
    pick all its points.
- **`falloff`** is how far outside the box the change fades out. The default is twice the
  longest move. The build stops and says where if it folds or tears the skin between
  neighbouring vertices. Widen `falloff` or move the points less. Parts of the body pushed
  through each other are not looked for. A `falloff` of 0 works only where no skin crosses
  the box, such as around a whole separate part.
- **`mask`** limits a cage to an area inside the box.
- **`"pair": true`** writes the left side and mirrors it.

Point rows apply in order. Cages add up, each reading the original uncaged creature.

## What to know

- A cage is the last step of a build. Mounts, sculpting, shapes, loose areas, materials,
  `rig.pivots` and other cages keep the places they have without it. To find a place for
  one of those, remove the cage first.
- The same goes for places on the creature in clips: a hold's `point`, and its `at` on skin,
  a bone or a limb, each row of a slide included. They move with the cage. A place in the
  scene stays put.
- A joint in the box moves but its axes do not rotate. Clips rebuild on moved joints; fitted landmarks need assembled pivots.
- A cage stretches what is there and adds no detail. For a large change, edit the
  [parts](creature-assembly.md) or the trunk instead.
- `report.json` lists each cage under `cages`, with how far it moves the skin and which
  joints it moves.
