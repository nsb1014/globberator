# Move parts out of each other

`motion clear` writes a candidate recipe and editable bounded pose correction, leaving rest mesh/input unchanged.

```sh
globberator motion clear RECIPE --clip walk --between mid,belly --out DIR
globberator try RECIPE DIR/ops.json --clip walk --compare
globberator apply RECIPE DIR/ops.json
```

Select [pairs](touch.md) via `--between A,B`, or all animated overlaps. Limb rest overlap is considered; other rest overlap: `overlapAtRest`. Mounted pairs beyond depth: `seatTooDeep`; deep fused joins: `unmeasured`; worsened join folds: `foldsDeeper` (not repaired).

## Use it last

Local repair, not whole-body path planning. [Contact intent](touch.md#say-what-is-meant), [soft](soft.md) compression and [mend](mend.md) skin correction serve different problems.

## What it keeps

Bone lengths, declared joint/[glide](glides.md) limits, planted feet, [holds](holds.md), floor and all other contact pairs (no new penetration, lost intended touch or reduced required gap). Undeclared joint intent defaults to zero; declare via contract (`articulation`/`bendLimits`). Root, trunk and linked bones fixed by default (`--joints` may allow eligible trunk joints). Foot planting constrained by joint limit, `--keep` and movement bound; if impossible, `broken` explains and not `cleared`. Nonloop endpoints/loop seam protected by default.

`--ease` extends outside `--from`/`--to`. Candidate re-posed with shapes, links, holds; `cleared` samples final keys, midpoints and touch/hold boundaries, not intermediate trials.

## Say what may move

| Option | Meaning |
| --- | --- |
| `--joints a,b` | Allowed joints, including eligible trunk/part (e.g. belly) |
| `--joints a.x=10*3` | x only, ≤10°, 3× reluctance |
| `--joints a.glide=0.05` | Extra [glide](glides.md) range of limb root, recipe units |
| `--keep a,b` | Fixed joints |
| `--most DEG` | Max turn per joint; default 25 |
| `--gap U` | Room in recipe units |
| `--ease S` | Time on each side of overlap; default 0.3 s |
| `--ends free` | Allow first/last pose changes |
| `--from S --to S` | Clip interval |

Full clay repair; exported LODs may differ. `--gap` adds clearance; `motion touch GAME.glb --lod all` measures actual export.

## Read the report

| Key | Meaning |
| --- | --- |
| `cleared` | All pairs clear, nothing worse |
| `pairs` | Depth `before`/`after`, time/duration |
| `joints` | `turns` of `mayTurn`, added speed; glide `goesM` of `mayGoM` |
| `leftOut` | Unused joints between parts, reason |
| `held` | Planted foot/hold movement on drawn skin |
| `madeWorse` | Other pairs deeper, lost touch or reduced gap |
| `broken` | Changed foot/hold/limit/floor, amount |
| `apart`, `alreadyWrong` | Wrong intent before repair; tool doesn't bring parts together |
| `unmeasured`, `unmeasuredHolds` | Unknown; `cleared` null at best |
| `checked` | Measured interval/sample count |
| `residual` | Remaining time, depth, `heldBackBy` |

If not cleared, `recipe.json` still contains best candidate. Residual controls: more joint turn, move the held target, more time, shape change.

## The change is a row you can edit

```json
"motion": {"corrections": [
  {"id": "walk-mid-belly", "clip": "walk", "amount": 1,
   "bones": {"mid_1_L": [[0, 0, 0, 0], [0.3, 0, 0, 2.3], [0.6, 0, 0, 0]]}}
]}
```

- Keys: seconds, degrees about parent x/y/z; applied after authored tracks/ops.
- `glides`: `{"fore_0_L": [[0, 0, 0], [0.3, -0.02, 0.01], [0.6, 0, 0]]}` (seconds, along/across in recipe units, clipped to glide range).
- `amount` 0–1 (0 disables); delete to undo.
- Re-run after clip edits: same `id` recomputed, never added to old row; if no repair remains, `removed` names omitted row.
- Rows apply in order (turns don't commute); new/recomputed row goes last. One clip per row, copies need their own.
