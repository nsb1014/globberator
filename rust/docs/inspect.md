# Find where a clip clips, pinches or tears

```sh
globberator inspect RECIPE.json --out review [--clips walk,run] [--top 4]
```

`review/inspect.png`: one finding per row, whole animal + close-up. `inspect.json`: clip, `peakTime` (s), measured location. Exported overlap: metres, witness pair, `lod`, mesh identity. Dense ground/strain/declared folds: recipe-space locations. `--top` 1–12 picture rows; `overlapFindings` lists all ordinary overlap findings in check priority order.

| On sheet | Meaning |
| --- | --- |
| Ring | Measured location, even behind foreground skin |
| Pink | Squeezed/stretched patch |
| Orange/blue | Implicated parts in context; darker shade = dark skin |
| Magenta dots | See-through exported overlap witnesses, not intersection surface |
| Red dots | Vertices below floor (horizontal recipe y=0) |

No invented marks for missing witnesses; dense samples may show ring only. Close-up reveals parts locally, preserving intervening skin. "Not proof of a collision" = ray left a separate patch, not demonstrated intersection; second named bone may be unrelated. Colors mark measurements, not a new collision test.

| Symptom | Tool/control |
| --- | --- |
| Pinched/thin joint | [mend](mend.md), [limb shape](limb-shape.md) |
| Parts intersect | [touch](touch.md), [clear](clear.md) |
| Intended compression | [soft](soft.md)/[pad](pads.md) |
| Limb-edge tear | [weights](rig-controls.md#refine-the-weights), [deform --diagnose](motion-audit.md#diagnose-one-fault-and-measure-one-edit) |
| Distant-ray exit | Local fold, not necessarily collision |

Ordinary overlap shares delivered mesh geometry with [check](check.md); representative witnesses rendered at their LOD/time without appearance textures. Dense ground, strain and declared folds remain dense. Declared depth within [contact intent](touch.md) excluded; GLB `motion touch` offers richer contact review.

## What counts as a finding

- Strain: ≥4 triangles, <0.5 rest area or >1.7× length; warning at 0.3 area or 2.5× length. Every key.
- Ordinary overlap: newly buried exported skin, check thresholds/intent. LOD0 keys incl one-shot endpoint; lower LODs only at LOD0 peaks, no added persistence. Excludes rest intersections and intended depth.
- Ground/declared fold: dense 15 Hz, ≥6 samples + one-shot endpoint; floor threshold one voxel; [Declared fold](#declare-intentional-deformations) separate-ray interpretation/own limit.
- Rest fused skin: `check`; full isolated joint bends: [rom](rig-pose.md); no clip needed.

`--top` prioritizes violated declarations then advisory findings across clips. Coverage counts moments; report holds times. No qualifying events → rest picture, not evidence of all samples. No clearance of rest, unsampled times or lower-LOD poses.

## Declare intentional deformations

```json
"expectations": {"deformations": [
  {"clip": "tuck", "bone": "paw_L", "kind": "fold",
   "region": {"center": [0.1, 0.04, 0.2], "radius": 0.025}, "limit": 0.008}
]}
```

Dense findings only (not exported ordinary overlap): copy clip/bone and `center` from `inspect.json`'s `restAt` (recipe units; build report uses metres).

| `kind` | `limit` |
| --- | --- |
| `compression` | Area share lost, 0 to <1 |
| `stretch` | Length multiplier ≥1 |
| `fold` | Depth in metres |

Within limit: `expected`; past it explicitly requested diagnostic fails. Rules checked even below ordinary thresholds; lowest overlapping limit wins. Fold never excuses actual contact/floor penetration.

`declaredDeformations.rules`: passed/failed/not tested. Compression/stretch need stretch; folds need overlap. Missing clip/sampler → not tested, gate null unless another fails. Passing = no matching violating event in sampled poses, not intersample clearance or qualifying geometry everywhere. Sample count is whole clip. If stricter (or earlier equal-limit) overlapping rule retains peak that cannot settle another region, latter not tested. `evidenceEvent` indexes saved events.

## What `check` measures in the file

Printed behavior findings name clip, joint/foot, time, coverage; complete measurements in saved `report` JSON.

| Report | Meaning |
| --- | --- |
| `gates.behavior.clips` | Slip, `bendLimits`, loop jumps, stiff trunk |
| `detail.wholeMeshGround` | Deepest skin below floor per LOD; fails if 3 points >3 mm under. [Off-ground](motion-controls.md#say-when-a-clip-is-on-the-ground) skipped; unspecified warns |
| `game.deformedContacts` | Advisory weighted-surface minimum height and vertical marker gap per foot/LOD |
| `diagnostics.deformation`, `diagnostics.clipping` | Dense strain, [exported ordinary overlap](check.md), dense ground/declared folds for built clips |

Loop endpoint failure >0.1% height or 0.1°; joint limit failure >0.1°. Behavior warns of apparent planted-foot drift in any clip. Explicit grounded clip additionally fails planted slide/sink. Known grounded clip lacking foot markers: unmeasured slide/sink, independent floor still can pass ([custom markers](skeleton.md#mark-a-foot)). Whole-mesh floor samples all skin, all LODs, keys+midpoints only.

Deformed contacts: sampled vertical heights, no horizontal slip. Tip on terminal bone uses `source:"terminalHostProxy"` (may include ankle, not fitted sole); authored heel/sole/toe unchanged; dedicated tips use their subtree. `denseVertices` counts pre-simplification candidates; `vertices` after, same >50% dominant weight. <3 → nonblocking `unavailable` (dense vs simplification loss). No grounded samples → `notApplicable`, not warning; printed `deformedContactsNotApplicable` count, report all rows. Not for dense-only exports or foreign GLB check without recipe. Advisory states do not alter marker/floor gates.
