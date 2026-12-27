# Move a limb's root over the body

A shoulder blade isn't fixed to the ribs. It rides over them, held by muscle, and carries the whole
leg along. Hips under loose skin, flippers and wings do the same to some degree. A glide lets the first bone of
a limb move over the surface it hangs from. It keeps its depth, turns with the curve, and follows the
body as it bends.

```json
"rig": {"glides": {
  "scapula": {"bone": "fore_0", "pair": true,
              "along":  {"way": [0, 0, 1], "range": [-0.09, 0.09]},
              "across": {"way": [0, 1, 0], "range": [-0.04, 0.04]}}
}},
"motion": {"clips": {"prowl": {"length": 1.2, "loop": true, "tracks": {
  "bone:fore_0_L.glide": [[0, -0.06, 0], [0.6, 0.07, 0.03], [1.2, -0.06, 0]]}}}}
```

Look at the path the limb takes: `globberator try RECIPE --clip prowl --paths fore --views side,front`.

## Write a glide

| Field | What it says |
| --- | --- |
| `bone` | The first bone of the limb or part. |
| `along` | `way` is the direction it goes, in the recipe's space, and is laid onto the surface. `range` is how far it may go back and forward from where it is built, in recipe units over the surface. It has 0 in it. |
| `across` | The same for a second way that crosses the first. Leave it out for a path that is a single line. |
| `on` | The part it goes over. `body` if left out. It must be clay. |
| `pair` | Adds the mirrored side. Leave `_L` and `_R` off `bone`. |
| `end` | `"stay"` keeps the foot or hand where the clip has it, and the joints between bend to allow it. `"free"` lets the whole limb go along. Left out, a leg's foot stays and anything else is free. |
| `blend` | How far from the limb the skin goes along with it. Left out, it fits the range. Too short is refused, because the skin would fold over. |

The range follows from the animal. In small mammals that walk crouched, moving the blade gives more than half of the
foreleg's step. In large ones that stand upright it gives far less. Hip joints are true sockets, so give a hip a
small range or none.

## Move it

- **In a clip**, key `bone:NAME.glide` with `[t, along]` or `[t, along, across]`. A key past the range is refused.
- **With a [driver](drivers.md)**, use the same name and the driver's value in place of the time. One
  value can then turn the arm and bring its shoulder along.
- **Over an explicit support schedule**, add the track with `overlay`. The planted feet stay planted.
- **With [`motion clear`](clear.md)**, which can shift the root as well as turn joints to part two shapes.

A foot that stays also stays when `motion.corrections` moves the root or turns the body under it. A
correction that turns the leg itself is meant to move the foot, and does.

If a track and a driver add up to more than the range, it stops at the range and the report says `cutShort`.

An extra bone, `fore_glide_L` or the like, carries the limb. The glide places it, so it can't be keyed.
The limb's own bones keep all their turns and their lengths.

## Read the result

Each clip has a `glides` row for each limb that moved: how far it went, and

| Key | What to do |
| --- | --- |
| `cutShort` | Ask for less, or widen `range`. |
| `endOff` | The foot moved, by how much and when, since the limb is too short to reach. Glide less, bend the limb more at rest, or set `end` to `"free"`. |

| `skinMovedAfter` | A pad, [soft skin](soft.md), or a shape that follows the limb itself, moved the body from under the root, or turned it by so many `degrees`. Keep it away from there. |
| `squeezedFlat` | At this time the skin under the root is folded flat, so it faces no way at all. Bend or shape the body less there. |
| `tooClose` | This limb and another that glides go apart or together by more than the skin between them can follow. Glide them less at the same time, or mount them further apart. |

The build report has `glides` too, with the `blend` in use, the `gap` to what stops it, and the limbs `beside` it that
glide too. `check` warns of `crowded` when there is too little skin for the glide.

## Look at the skin

No number says how much stretch is too much, so look, at normal speed, at both ends of the glide:

1. `globberator try RECIPE --clip prowl` shows the clip.
2. `globberator motion deform GLB --bones fore_0_L,ribs` lists how far the skin is drawn out and squeezed at each detail
   level, as its first and last hundredth.
3. `globberator motion deform GLB --diagnose DIR --recipe RECIPE` finds the worst patch and draws it at rest, at its worst and
   just before and after. Run it again with `--like DIR/diagnosis.json` after an edit to compare the same patch.

To ease a bad patch, in this order: glide less, share the motion with the joints, widen `blend`, then paint the
[weights](motion-audit.md#check-deformation-on-every-lod-motion-deform) or turn on a [shape](shapes.md).

## Limits

- The path is walked over the clay of the part it goes over, step by step from the root, so it can't jump to the far side of a
  thin body or across a gap. If the surface ends or turns too sharply before the end of `range`, the build
  stops and says how far it got.
- It follows the bones of the part in `on` and the shapes on that part's skin, also those that come on with a bend. It doesn't follow [loose
  skin](loose.md), a pad, soft skin that is pressed, or a shape that comes on with the limb itself. `check` warns of `overLoose` or `skinMovedAfter`.
- The skin eases round the root. It isn't a second skin that slides over muscle, so a long glide
  stretches it on one side and gathers it on the other. For a bulge over the blade, turn on a [shape](shapes.md) with the same driver.
- It doesn't go over a cage, a kept mesh or a part that a [link](links.md) moves.
- A stiff plate that moves in a straight line needs only a [slide](rig-controls.md#slide-a-part-along-a-line).

## In the exported file

The carrier is an ordinary bone with baked keys. The GLB's scene extras list each one under `glides` with its
range in meters. An engine that moves a limb's root itself has to find the surface itself too.
