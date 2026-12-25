# Shape a limb: haunches, shoulders and paddles

A limb's `radii` make a round tube. Real limbs are rarely round. A thigh is deep from front to back and flat from
side to side, most of it lies behind the bone, and it begins above the hip. A tube looks like a pipe stuck on
the body, above all when it swings. Give the limb `sections` for its real shape.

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

1. **Start above the joint.** A first section at -0.3 to -0.6 gives the muscle that covers the hip or the shoulder. It belongs
   to the limb's first bone and turns with it.
2. **Put the mass where the muscle is.** On a hind leg that is behind the thigh and high on the shin. Tendon and bone below are
   thin.
3. **Let the joint show.** Narrow the sections toward a knee or an elbow and leave the shin its radius.
4. **Keep the inner side flat,** so that two thighs don't meet.
5. **Look at it bent:** `rom RECIPE --joints hind_0_L --out DIR` draws the joint both ways.

## Let a limb or a head flow into the body

A limb or a head can share one skin with the body and still look stuck on, with a round cap where it begins. Put the joint first, then
shape the skin over it.

1. **Put the joint where the animal turns.** `mount.depth` places it on a line out from the middle of the body: 0 is the middle and 1 the
   surface. It moves the joint and not only the skin, so set it for the hip or shoulder you want. A joint near the surface leaves half
   of a thick thigh standing out as a knob, and real hips and shoulders lie deeper. On a walker, 0.5 to 0.7 is worth a try.
2. **If the joint is right, change only the shape.** Carry the muscle over it with [`sections`](#make-it-look-alive) that start above it. A part
   that stands on the surface sinks with [`inset`](creature-assembly.md#seat-a-part-on-the-surface).
3. **Widen the blend.** `rootBlend` on a limb fills the crease at its root. It is 0.05 units unless you set it, which is narrow on a thick
   limb. Try about the limb's first radius. On a head, a snout or another part, set `blend` in its `params`, or on each of its `shapes`.

Too much blend swells the body round the join and washes out small forms such as a brow. A limb that is `joined` blends only near its root. For
one that lies in the body along its length, set [`surface`](rig-controls.md) to `continuous`. `independent` and `separate` never blend.

Judge it in plain clay, at rest and then in a clip that uses the joint:

```sh
globberator render RECIPE --views three_quarter,rear,top,head --out DIR
globberator render RECIPE --clip walk --views joint:hind_0_L,three_quarter --frames 5 --out DIR
```

The outline from above and behind shows a cap at once. If the join is smooth at rest but swivels or caves in as it moves, more blend
won't help. Look at the joint's place and at the skin's weights, as the next section does.

## Let the skin follow a deep swing

Skin far from a joint has a long way to go when the limb turns. If only a narrow band takes part, it tears open on
one side and folds over itself on the other. `skinSpread` widens the band with the distance from the joint:

```json
{"uid": "hind", "skinSpread": 0.7}
```

- **It is off until you set it.** Start at 0.7 for a haunch, a shoulder or a flipper, and look at both ends of the swing. The skin close to the joint stays crisp and the limb stays firm.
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

The clay's triangles don't follow the joints, and a detail level keeps the ones that matter at rest. A shoulder or a knee
that bends far then goes angular in the smaller levels. Modelers put loops of edges round such a joint. `rings` does that
for the joints you name:

```json
{"skin": {"rings": ["arm_0", "hind_1"]}}
```

- **Name the bone below the joint:** `hind_1` for the knee, `fore_0` for the shoulder. Without `_L` or `_R` it means both sides. A
  limb's `uid` means all its joints.
- **Name only joints that bend far.** Rings take triangles from the rest of the body. A level has the same count as before and
  keeps only as many rings as it has room for, so a list of every small joint does little for any of them. The most is 24
  joints, counting both sides.
- **What to expect:** in tests on a shoulder, a hip, an elbow and a knee, a far bend was 15 to 55% nearer to the full skin at 6,000 and
  2,500 triangles. The form at rest got a little rougher at some joints at 2,500. At 14,000 there is little to gain.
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

A paddle is the same tool: a small `out` and `in`, and a long `back` that shrinks toward the tip. Keep the thin side above
one `clay.voxel`, or its edge comes out ragged. [Finer clay](clay-detail.md) on the limb lets it be thinner.

For a mass that isn't round the bone, such as a crest or a hump, add a [volume](volumes-and-membranes.md) or a
[sculpt stroke](sculpting.md). A limb has `sections` or `shapes`, not both.
