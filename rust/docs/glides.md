# Move a limb's root over the body

Glide moves a limb root over curved clay (e.g. scapula over ribs), following surface depth/orientation. Straight stiff movement: [slide](rig-controls.md#slide-a-part-along-a-line).

```json
"rig": {"glides": {
  "scapula": {"bone": "fore_0", "pair": true,
              "along":  {"way": [0, 0, 1], "range": [-0.09, 0.09]},
              "across": {"way": [0, 1, 0], "range": [-0.04, 0.04]}}
}},
"motion": {"clips": {"prowl": {"from": "rest", "ground": false, "length": 1.2, "loop": true, "tracks": {
  "bone:fore_0_L.glide": [[0, -0.06, 0], [0.6, 0.07, 0.03], [1.2, -0.06, 0]]}}}}
```

Paired forelimb example: declare joint ranges for stay-end compensation; glide has its own translation range. Path: `globberator try RECIPE --clip prowl --paths fore --views side,front`.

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

Anatomical travel: scapula may move substantially; true hip sockets usually little or none.

## Move it

- Clip: `bone:NAME.glide` keys `[t,along]` or `[t,along,across]`; out-of-range key refused.
- [Driver](drivers.md): same track keyed by driver value instead of time; can coordinate arm turn and shoulder travel.
- Support schedule: `overlay`; planted feet stay planted.
- [`motion clear`](clear.md) can shift root and turn joints to separate shapes.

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

Build `glides`: effective `blend`, `gap` to boundary and other gliding limbs `beside`; `crowded` means insufficient skin.

## Look at the skin

`try RECIPE --clip prowl` shows travel endpoints/playback. `motion deform GLB --bones fore_0_L,ribs` measures first/last percentiles per LOD; [diagnose/like](motion-audit.md#check-deformation-on-every-lod-motion-deform) compares the same patch. Stretch fixes: reduce travel, share joint motion, widen blend where anatomical, adjust weights/shapes.

## Limits

- Walks the surface stepwise from root; cannot jump across gaps/far side of thin body. Ends/sharp turns before `range` stop build with attainable distance.
- Follows `on` bones and skin shapes, incl. bend shapes. Not [loose skin](loose.md), pads, pressed soft skin or shapes following the limb itself (`overLoose`/`skinMovedAfter`).
- Skin eases around root; long travel stretches/gathers it, not a separate sliding layer. Bulge: [shape](shapes.md) with same driver.
- No cage, kept mesh or [linked](links.md) part.


## In the exported file

Carrier = ordinary baked bone; GLB scene extras `glides` list metre ranges. Runtime root movement must find surface independently.
