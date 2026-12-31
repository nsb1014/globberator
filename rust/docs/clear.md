# Move parts out of each other

`globberator motion clear RECIPE --clip walk --between mid,belly --out DIR`; inspect candidate `ops.json` with [try](try.md), apply to accept. Input/rest mesh unchanged; [touch selectors](touch.md) or all animated overlaps. Limb rest overlap included, other rest `overlapAtRest`; mounted excess `seatTooDeep`; fused `unmeasured`; join `foldsDeeper` not repaired.

## Use it last

Bounded pose repair, not path planning. For intended [touch](touch.md#say-what-is-meant), [soft](soft.md) or [mend](mend.md) skin response use their contracts.

## What it keeps

Bone lengths, declared joint/[glide](glides.md) limits, planted feet/[holds](holds.md), floor, every other pair (no added penetration/lost touch/reduced required gap). Undeclared joint intent zero; use articulation/bendLimits. Root/trunk/linked fixed default; eligible trunk via --joints. Foot constraints breaking limit/keep/movement bound → `broken`, not cleared. Endpoints/seam protected. Ease may exceed requested interval; final candidate reposed with shapes/links/holds, judged keys/midpoints/touch+hold boundaries, not trials. Full clay; exported LODs may differ, measure with `motion touch GAME.glb --lod all`.

## Say what may move

`globberator help motion clear` lists options. Special selectors `--joints a.x=10*3` (x only, ≤10°, 3× reluctance), `--joints a.glide=0.05` (extra root glide, recipe units); `--most` default 25°, `--ease` 0.3s each side, `--gap` recipe units. `--ends free` releases endpoints.

## Read the report

`cleared`: all pairs clear, nothing worse; `pairs`: before/after depth/time/duration; `joints`: turns/mayTurn/added speed, glide goesM/mayGoM; `leftOut`: excluded joints/why; `held`: planted foot/hold movement on drawn skin; `madeWorse`: other pair depth/touch/gap; `broken`: foot/hold/limit/floor change; `apart/alreadyWrong`: preexisting intent, no bringing together; `unmeasured/unmeasuredHolds`: null cleared at best; `checked`: interval/count; `residual`: time/depth/heldBackBy. Uncleared recipe.json best candidate; residual controls turn bound, held target, time, shape.

## The change is a row you can edit

```json
"motion": {"corrections": [
  {"id":"walk-mid-belly","clip":"walk","amount":1,"bones":{"mid_1_L":[[0,0,0,0],[0.3,0,0,2.3],[0.6,0,0,0]]}}
]}
```

Keys seconds, parent-local xyz degrees after authored tracks/ops. `glides`: `{"fore_0_L":[[0,0,0],[0.3,-0.02,0.01],[0.6,0,0]]}` seconds/along/across recipe units, clipped to range. Amount 0–1; 0 disables/delete undo. Same id recomputed not stacked; removed if no repair remains. Order matters, new/recomputed last; one clip/row, copies need own.
