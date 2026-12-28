# Move a limb's root over the body

Move a limb root along curved clay (e.g. shoulder blade over ribs), carrying the limb with the surface's depth and orientation. For a stiff part moving on a straight line, use a [slide](rig-controls.md#slide-a-part-along-a-line) instead.

```json
"rig": {"glides": {
  "scapula": {"bone": "fore_0", "pair": true,
              "along":  {"way": [0, 0, 1], "range": [-0.09, 0.09]},
              "across": {"way": [0, 1, 0], "range": [-0.04, 0.04]}}
}},
"motion": {"clips": {"prowl": {"from": "rest", "ground": false, "length": 1.2, "loop": true, "tracks": {
  "bone:fore_0_L.glide": [[0, -0.06, 0], [0.6, 0.07, 0.03], [1.2, -0.06, 0]]}}}}
```

This fragment assumes a paired forelimb with declared joint ranges for any stay-end compensation; the glide declares translation range separately. Inspect the path: `globberator try RECIPE --clip prowl --paths fore --views side,front`.

## Write a glide

| Field | What it says |
| --- | --- |
| `bone` | The first bone of the limb or part. |
| `along` | `way` is the direction it goes, in the recipe's space, and is laid onto the surface. `range` is how far it may go back and forward from where it is built, in recipe units over the surface. It has 0 in it. |
| `across` | The same for a second way that crosses the first. Leave it out for a path that is a single line. |
| `on` | The part it goes over. `body` if left out. It must be clay. |
| `pair` | Adds the mirrored side. Leave `_L` and `_R` off `bone`. |
| `end` | `"stay"` solves to retain the authored endpoint; `"free"` moves the whole limb. Default is stay for legs, free for others. |
| `blend` | How far from the limb the skin goes along with it. Left out, it fits the range. Too short is refused, because the skin would fold over. |

Choose travel from observed anatomy (scapula travel may be substantial; true hip sockets usually allow little or none).

## Move it

- **In a clip**, key `bone:NAME.glide` with `[t, along]` or `[t, along, across]`. A key past the range is refused.
- **With a [driver](drivers.md)**, use the same name and the driver's value in place of the time. One
  value can then turn the arm and bring its shoulder along.
- **Over an explicit support schedule**, add the track with `overlay`. The planted feet stay planted.
- **With [`motion clear`](clear.md)**, which can shift the root as well as turn joints to part two shapes.

Stay-end compensation also runs when corrections move the root or body, not when the correction explicitly rotates the leg. Summed tracks and drivers clamp to range (`cutShort`). An automatically placed carrier bone (e.g. `fore_glide_L`) cannot be keyed; limb lengths remain, though stay-end compensation can change rotations.

## Read the result

Each clip has a `glides` row for each limb that moved: how far it went, and

| Key | What to do |
| --- | --- |
| `cutShort` | Ask for less, or widen `range`. |
| `endOff` | Endpoint movement, amount and time when it cannot reach. Glide less, revise pose, or use `end: "free"` if the endpoint need not stay. |
| `endPointError`, `endTurnError` | Stay-solve position (recipe units) and angular residual (degrees), at baked keys before later skin effects. These are not final GLB guarantees. |
| `skinMovedAfter` | A pad, [soft skin](soft.md), or a shape that follows the limb itself, moved the body from under the root, or turned it by so many `degrees`. Keep it away from there. |
| `squeezedFlat` | At this time the skin under the root is folded flat, so it faces no way at all. Bend or shape the body less there. |
| `tooClose` | This limb and another that glides go apart or together by more than the skin between them can follow. Glide them less at the same time, or mount them further apart. |

The build report has `glides` too, with the `blend` in use, the `gap` to what stops it, and the limbs `beside` it that
glide too. `check` warns of `crowded` when there is too little skin for the glide.

## Look at the skin

Inspect both travel endpoints and playback with `globberator try RECIPE --clip prowl`. Quantify local stretching with `motion deform GLB --bones fore_0_L,ribs` (first/last percentiles at each LOD), or use [diagnose/like](motion-audit.md#check-deformation-on-every-lod-motion-deform) to compare the same patch after a change. Reduce excess travel, share motion with joints, widen blend where anatomical, or adjust weights/shapes.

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
