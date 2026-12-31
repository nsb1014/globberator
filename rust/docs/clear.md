# Move parts out of each other

`globberator motion clear RECIPE --clip walk --between mid,belly --out DIR`. Inspect the candidate `ops.json` with [try](try.md); apply to accept. The input and rest mesh stay unchanged. Use [touch selectors](touch.md) or omit the pair for all animated overlaps. Limb overlap at rest is included; other rest overlap is `overlapAtRest`. Mounted excess is `seatTooDeep`, fused overlap is `unmeasured` and deeper join folds are `foldsDeeper` (not repaired).

## Use it last

This is bounded pose repair, not path planning. See [touch intent](touch.md#say-what-is-meant), [soft](soft.md) or [mend](mend.md) for skin response.

## What it keeps

Bone lengths, declared joint and [glide](glides.md) limits, planted feet, [holds](holds.md), floor clearance and every other pair (no added penetration, lost touch or reduced required gap). Undeclared joint intent defaults to zero; set `articulation` or `bendLimits`. Root, trunk and linked bones are fixed by default; `--joints` can allow eligible trunk joints. If keeping a foot planted would break a limit, movement bound or `--keep` constraint, the result is `broken`, not cleared. Endpoints and seam are protected.

Easing may extend beyond the requested interval. The final candidate is posed with shapes, links and holds. It is judged at keys, midpoints and touch or hold boundaries, not at intermediate trials. Repair uses full clay; exported detail levels may differ. Measure with `motion touch GAME.glb --lod all`.

## Say what may move

`globberator help motion clear` lists options. Special selectors:

- `--joints a.x=10*3`: x axis only, at most 10 degrees, three times the reluctance.
- `--joints a.glide=0.05`: extra root glide, in recipe units.

`--most` defaults to 25 degrees. `--ease` defaults to 0.3 seconds on each side. `--gap` is in recipe units. `--ends free` releases endpoints.

## Read the report

| Field | Meaning |
|---|---|
| `cleared` | All pairs clear without making anything worse. |
| `pairs` | Before and after depths, times and durations. |
| `joints` | `turns`, `mayTurn` and added speed; glide `goesM` and `mayGoM`. |
| `leftOut` | Excluded joints and reasons. |
| `held` | Movement of planted feet and holds on drawn skin. |
| `madeWorse` | Other pairs with worse depth, touch or gap. |
| `broken` | Foot, hold, limit or floor changes. |
| `apart`, `alreadyWrong` | Preexisting violations of intent. It does not bring parts together. |
| `unmeasured`, `unmeasuredHolds` | Unknown; cleared is null at best. |
| `checked` | Interval and sample count. |
| `residual` | Remaining time, depth and `heldBackBy`. |

If not cleared, `recipe.json` contains the best candidate. Residual controls: turn bounds, held target, time or shape.

## The change is a row you can edit

```json
"motion": {"corrections": [
  {"id":"walk-mid-belly","clip":"walk","amount":1,"bones":{"mid_1_L":[[0,0,0,0],[0.3,0,0,2.3],[0.6,0,0,0]]}}
]}
```

Keys use seconds and parent-local xyz degrees, applied after authored tracks and ops. `glides`: `{"fore_0_L":[[0,0,0],[0.3,-0.02,0.01],[0.6,0,0]]}` gives seconds, distance along and across in recipe units, clipped to range. Amount runs from 0 to 1; zero disables, deletion undoes.

The same ID is recomputed, not stacked. It is removed if no repair remains. Row order matters; a new or recomputed row goes last. A row serves one clip; copies need their own.
