# Shape a limb: haunches, shoulders and paddles

`sections` gives asymmetric flesh around bones instead of a round `radii` tube.

```json
{"uid": "hind", "generator": "chain", "role": "leg",
 "mount": {"bind": ["r0", "r1", 0.15], "theta": -25, "depth": 0.75},
 "segments": [[0.09, -0.2, 0.1], [0, -0.24, -0.1], [0, -0.13, 0.05]],
 "radii": [0.09, 0.075, 0.05, 0.04],
 "sections": [
   {"at": -0.45, "front": 0.11, "back": 0.13, "out": 0.07},
   {"at": 0.2, "front": 0.13, "back": 0.17, "out": 0.075},
   {"at": 0.75, "front": 0.08, "back": 0.12, "out": 0.06},
   {"at": 1, "front": 0.065, "back": 0.06, "out": 0.05, "in": 0.05}]}
```

- **`at`** is the place along the limb: 0 is the first joint, 1 the next, 0.5 half way between. From -1 to 0 it is above the
  first joint, on the line of the first bone, inside the body.
- **`front`, `back`, `out` and `in`** are how far the flesh reaches from the bone, in recipe units. One that you leave out keeps
  the limb's radius there. So do the joints before the first section and past the last.
- **Which way is front:** forward on a limb that hangs down. On any other it turns with the limb the shortest way, so on a
  flipper held out to the side, `front` is the leading edge and `out` is the top. Each bone after the first turns on from the
  one before it. To choose for yourself, or where the first bone points straight up, give the limb `"sectionsFront": [0, 0, 1]`.
  On a limb raised overhead, `out` faces the body, as the outside of a raised arm does.
- **A point:** give the last joint a radius of 0. It ends where it gets thinner than the clay's `voxel`, a little short of the joint.

Between two sections the shape flows smoothly and never swells past either. The right side is the mirror image.

## Make it look alive

A section at -0.3 to -0.6 can cover a hip/shoulder, bound to the first bone.
`rom RECIPE --joints hind_0_L --out DIR` draws both bend directions.

## Let a limb or a head flow into the body

A fused limb or head can still look stuck on.

- `mount.depth`: pivot position, 0 body centre, 1 surface. A superficial pivot leaves a thick thigh protruding; 0.5–0.7 may suit a walker.
- `sections` starting above the pivot carry muscle over it; [`inset`](creature-assembly.md#seat-a-part-on-the-surface) seats surface parts without moving the pivot.
- `rootBlend` fills the root crease (default 0.05 units; about the first limb radius may suit a thick limb). Parts use `params.blend` or shape blends. Too much blend swells the join and erases details.
- `joined` blends near the root; `continuous` throughout; `independent` and `separate` do not blend ([surface types](rig-controls.md)).

```sh
globberator render RECIPE --views three_quarter,rear,top,head --out DIR
globberator render RECIPE --clip walk --views joint:hind_0_L,three_quarter --frames 5 --out DIR
```

A smooth rest join caving in during motion suggests wrong pivots/weights, not more blend.

## Let the skin follow a deep swing

`skinSpread` widens the bend band with distance from the joint to reduce tears and foldover:

```json
{"uid": "hind", "skinSpread": 0.7}
```

- **It is off until you set it.** Try 0.7 for a haunch, shoulder or flipper. The skin close to the joint stays crisp and the limb stays firm.
- **The price:** the skin that is squeezed gets a little tighter on a deep swing, and the limb sinks into the body a
  little as it turns. Use less where that shows more than the tearing did.
- **Higher,** up to 1.5, is smoother still and costs more of both.
- **A list** such as `[0.7, 0.3]` does the next joints too. A knee or an elbow of bone looks best left at 0. A
  flipper or a tentacle takes more.
- **What it can't do:** a thigh swung right up against the belly still makes a crease there, as a real one does. Share
  such a swing with the pelvis or the limb's `girdle` bone (`describe --part chain`).

It works with or without `sections`. A limb whose `surface` is `independent` has no skin across its root to spread.
Joints and feet stay where they were, and one limb never takes on another's bones.
Where limbs stand so close that their spreads want the same skin, each gets a part of it. The build report's `skinSpread` has a row for
each joint, and `settled` is false if the solver ran out of rounds.

## Keep the form of a bend with fewer triangles

Low LOD bends can turn angular because simplification favors rest geometry. `rings` adds edge loops around named joints:

```json
{"skin": {"rings": ["arm_0", "hind_1"]}}
```

- **Name the bone below the joint:** `hind_1` for the knee, `fore_0` for the shoulder. Without `_L` or `_R` it means both sides. A
  limb's `uid` means all its joints.
- Rings share existing triangle budgets; fewer deep-bending joints preserve more rest detail elsewhere. Max 24 joints including both sides.
- **What it can't do:** it doesn't change how the skin bends. For a crease or a tear use `skinSpread`, or
  [mend the bend](mend.md).
- **Look at it:** `build RECIPE.json --out DIR`, then `render --glb DIR/NAME.glb --lod 2 --clip CLIP --frames 8 --wire --out DIR`.

It covers the clay, not feathers, plates or a mesh of its own. `build` prints `skinRings`, with a row for each joint:

- `rings`, `apart` and `around` are what was cut into the full skin: how many, how far apart and how long. A joint that no clay
  blends across has 0 and says `why`.
- `levels` is what each detail level kept, largest first. `at` is where, by how much of the skin goes with the bone: 0.5 is the
  middle of the bend. `points` is how many points it has on each of those, and `leftOut` how many rings it doesn't have. An empty
  list means that the level had no room for that joint. Name fewer joints, or give it more triangles.

The cuts leave the skin where it was at rest. In a bend the full skin moves a hair, because an edge now bends where it was
straight. A dent from [soft skin](soft.md) can settle a little differently.

## Paddles and other forms

For a paddle, use small `out`/`in` and long `back` tapering toward the tip.
Above one voxel is a minimum, not reliable resolution; aim for about three cells across thin edges with [finer clay](clay-detail.md).

For a mass that isn't round the bone, such as a crest or a hump, add a [volume](volumes-and-membranes.md) or a
[sculpt stroke](sculpting.md). A limb has `sections` or `shapes`, not both.
