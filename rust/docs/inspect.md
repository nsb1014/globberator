# Find where a clip clips, pinches or tears

`globberator inspect RECIPE --out review --clips walk --top 4`. Each finding has a whole-animal view and close-up in `inspect.png`. `inspect.json` names the clip, peakTime (seconds) and location. Exported overlap uses metres, witness pairs, detail level and mesh identity. Dense ground, strain and declared folds use recipe coordinates. `--top` shows 1–12 rows; `overlapFindings` lists all ordinary overlap findings in check priority order.

| Mark | Meaning |
|---|---|
| Ring | Measured location, even when hidden. |
| Pink | Strain patch. |
| Orange/blue | Implicated parts in context (darker shade means dark skin). |
| Magenta dots | Exported witnesses shown through the skin, not an intersection surface. |
| Red dots | Vertices below the floor (recipe y=0). |

Missing witnesses are not invented. A dense ring may have no dots. The close-up reveals the implicated parts locally and preserves intervening skin. "Not proof of a collision" means a ray left a separate patch; the second bone may be unrelated. Colors are not an additional test. Exported witnesses are rendered at their named detail level and time without baking appearance textures. For more contact measurements, see [touch](touch.md). Shape, pose, weight, pivot or skin repairs: [review](review.md#look-closer-at-one-thing), [limb shape](limb-shape.md), [pads](pads.md), [weights](rig-controls.md#refine-the-weights).

## What counts as a finding

- Strain: at least four triangles with less than half their rest area or more than 1.7 times their length. Warning at 0.3 of rest area or 2.5 times the length. Every key is sampled.
- Ordinary overlap: the same scope, thresholds and intent as [check](check.md).
- Ground and declared folds: dense sampling at 15 Hz, at least six samples plus the one-shot endpoint. Floor threshold is one voxel. Declared folds have their own limit and separate-ray measurement.
- Rest fused skin: check. Isolated joint range: [rom](rig-pose.md). No clip needed.

The top rows prioritize declared violations, then advisory findings. Sample times are saved in the report. No events produces a rest image, not proof of coverage.

## Declare intentional deformations

```json
"expectations":{"deformations":[{"clip":"tuck","bone":"paw_L","kind":"fold","region":{"center":[0.1,0.04,0.2],"radius":0.025},"limit":0.008}]}
```

Dense findings only. Copy clip, bone and center from `inspect.json`'s restAt (recipe units; the build report uses metres).

| Kind | Limit |
|---|---|
| `compression` | Share of area lost, from 0 to below 1. |
| `stretch` | Length multiplier, at least 1. |
| `fold` | Depth in metres. |

Within a limit the finding is expected. Exceeding it fails the requested applicable diagnostic. Rules are checked even below ordinary thresholds; the lowest overlapping limit wins. A fold rule never excuses actual contact or floor penetration.

`declaredDeformations.rules` lists passed, failed and not tested rules. Compression and stretch need the stretch check; folds need overlap. A missing clip or sampler makes the gate null unless another rule fails. A pass means no matching violation at sampled poses. It does not prove qualifying geometry everywhere or clearance between poses. The sample count covers the entire clip. If a stricter or earlier equal-limit overlapping rule retains a peak that cannot settle another region, the latter is not tested. `evidenceEvent` indexes the saved events.

## What `check` measures in the file

The saved report holds full results. Printed behavior gives the clip, joint or foot, time and coverage.

- `gates.behavior.clips`: apparent planted-foot slip warns in any clip. Includes bend limits, loop jumps and a stiff trunk. A loop fails if its endpoints differ by more than 0.1% of height or 0.1 degrees. A joint fails if it exceeds its limit by more than 0.1 degrees. Explicit ground contact fails for planted slide or sink. Without marked feet those are unmeasured, but the independent floor check is still judged ([mark a foot](skeleton.md#mark-a-foot)).
- `detail.wholeMeshGround`: samples all skin at every detail level, at keys and midpoints only. A dip between samples is missed, so watch the clip too. It fails when three points are more than 3 mm under. Off-ground clips are skipped and unspecified ground intent warns ([ground intent](motion-controls.md#say-when-a-clip-is-on-the-ground)).
- `diagnostics.deformation` and `diagnostics.clipping`: dense strain, ground and declared folds, plus [exported overlap](check.md) for built clips.
- `game.deformedContacts`: advisory minimum vertical weighted-surface height and marker gap for each foot and detail level, not horizontal slip. `terminalHostProxy` can include ankle skin, not a fitted sole. Authored heel, sole and toe remain unchanged; a dedicated tip uses its subtree. `denseVertices` counts candidates before simplification and `vertices` after it, both with more than 50% dominant weight. Fewer than three gives unavailable, naming whether dense coverage or simplification caused it. No grounded samples gives notApplicable, counted in printed `deformedContactsNotApplicable`; all rows are saved. Excludes dense-only and foreign GLBs without a recipe. None of these states changes the marker or floor gates.
