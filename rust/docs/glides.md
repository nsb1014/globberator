# Move a limb's root over the body

Glides move a limb root over curved clay, following depth and orientation (for example, a scapula). Straight movement uses [slide](rig-controls.md#slide-a-part-along-a-line).

```json
"rig":{"glides":{"scapula":{"bone":"fore_0","pair":true,
 "along":{"way":[0,0,1],"range":[-0.09,0.09]},"across":{"way":[0,1,0],"range":[-0.04,0.04]}}}},
"motion":{"clips":{"prowl":{"from":"rest","ground":false,"length":1.2,"loop":true,
 "tracks":{"bone:fore_0_L.glide":[[0,-0.06,0],[0.6,0.07,0.03],[1.2,-0.06,0]]}}}}
```

The glide has its own range; stay-end solves within joint ranges.

## Write a glide

- `bone`: first limb or part bone. `pair` mirrors it; omit the side suffix.
- `along` and the optional crossing `across`: `way` is a recipe-space direction projected onto the surface; `range` is the signed distance along the surface in recipe units, including 0.
- `on`: clay part, default body. `end:"stay"` retains the authored end (default for legs); `end:"free"` moves the limb (default otherwise).
- `blend`: skin influence distance. By default it fits the range; a value that is too short is refused.

## Move it

Clip keys for `bone:NAME.glide` are [t,along] or [t,along,across]. Out-of-range keys are refused. A [driver](drivers.md) keys by value. A support-schedule `overlay` retains plants. [Motion clear](clear.md) can shift the root and joints.

Stay-end compensation runs for root or body corrections unless the correction explicitly rotates the limb. Summed tracks and drivers clamp to range (`cutShort`). The automatic carrier, such as `fore_glide_L`, cannot be keyed. Segment lengths stay fixed.

## Read the result

Clip `glides` reports travel and:

- `cutShort`: reduce or widen range. `endOff`: movement and time of an unreachable endpoint; use less glide, change pose or free the end.
- `endPointError` is reported in recipe units, and `endTurnError` in degrees at baked keys before skin effects. These are not guarantees of the exported GLB.
- `skinMovedAfter`: a pad, [soft skin](soft.md) or limb-following shape displaces or turns the host (turn reported in `degrees`); the glide is not recomputed against those later deformations.
- `squeezedFlat`: flattened host and time; reduce the bend or shape.
- `tooClose`: nearby glides exceed available skin span. Reduce simultaneous travel or separate mounts.
- The build's `glides` reports effective `blend`, boundary `gap`, neighbours `beside`, and `crowded` (insufficient skin).

## Look at the skin

`try RECIPE --clip prowl --paths fore --views side,front`. `motion deform GLB --bones fore_0_L,ribs` reports first and last percentiles per LOD. Use [diagnose/like](motion-audit.md#check-deformation-on-every-lod-motion-deform) to compare the same patch.

## Limits

The glide follows the surface stepwise from the root; it cannot jump gaps or cross to the far side of thin skin. Ends or sharp turns refuse the build and report attainable range.

Glides follow host bones and bend shapes, but not [loose skin](loose.md), pads, pressed soft skin or limb-following shapes (`overLoose` or `skinMovedAfter`). Skin eases, stretches and gathers; there is no separate sliding layer. A [bulge](shapes.md) can use the same driver. Cages, kept meshes and [linked](links.md) parts are unsupported.

## In the exported file

An ordinary baked carrier bone is exported. Scene extras `glides` give ranges in metres. Runtime movement must find the surface independently.
