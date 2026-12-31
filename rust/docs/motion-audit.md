# Audit an exported clip

## Feet, joints and the ground: `motion audit`

`globberator motion audit GAME.glb --recipe RECIPE`. [Inspect](inspect.md) visual witnesses; `globberator help motion audit` args.

Feet via groundSupports (generated roles, terminal heel/toe, central supports); older/external usable footfalls or paired markers, not hand/prop/unknown sockets. Explicit grounded but feet missing: clean:null/unmeasuredSupportClips, in-place stride/speed unknown, root measured; legless can pass independent floor. [Mark foot](skeleton.md#mark-a-foot). Matching recipe exported bind + skeleton chain/hinge intent, no clay; conflicts checked; reported dense fallback for unmatched bind or skin hold validation. Missing requested hinges: clean:null, unmeasuredRecipeChains clip/chain/joint/missing joints; measured findings retained.

Samples keys/midpoints/plant+release; finding clip/chain/interval seconds.

| Kind | Meaning |
|---|---|
| slip | Planted drift >2% height; wrap stance; in-place adds speed×t, root world; world slips againstRoot ratio/direction |
| doubledRoot | ≥2 planted supports root direction (cosine >0.9) and 0.6–1.4× travel; ratios/min cosine/pelvis relative motion. One support slip/hypothesis |
| reversedAxis | Against rest reference >1 sample, peak/interval |
| jointLimit | >8° past limit |
| keyPenetration | LOD0 below floor, one finding/key run, deepest key/depth/dominant chain |
| betweenKeyCrossing | Clear keys, midpoint under; dominant chain |
| conflict | Recipe ambiguous writes even build refusal |

strides travel/cycle m + recipe units (root translation or planted speed).

## Check deformation on every LOD: `motion deform`

`globberator motion deform GAME.glb --bones a,b --against BEFORE.glb`. Keys/all LODs, owning bone triangle area scale √(A/A₀): p99Stretch/p01Compression/extremes/worst clip/time; against weightChange rest-position match, changed vertices/summed bone change. Simplification weight-dependent, LOD0 repair may worsen coarse. corrections: paint/diffusion/twist/[shapes](mend.md), no auxiliary bones (reason).

## Diagnose one fault and measure one edit

`globberator motion deform GAME.glb --diagnose DIR --recipe RECIPE`; --like DIR/diagnosis.json repeats exact clip/keys/LOD/region/camera. Default LOD0, max bone p99. Diagnosis: clip/time/LOD/bone/chain, rest sphere/count/weights, adjacent keys where p95 >half peak excess, previous/worst/next p95. Five same-camera crops marked rest, weights, three pose heats+bone path. Heuristics: weights median edge-weight change vs rest; geometry median rest aspect vs whole LOD; motion rest rotation/max adjacent step and axis/limit findings. likely max score, control skin.paint or mend for far bend/sound weights; advisory. Like before/after/change/maxTimeShift; repeat undo to verify.

## Body transfer on a gait

`globberator inspect RECIPE --glb GAME.glb --clips trot --out DIR`: body-N.png per clip front/side pelvis/chest drift-removed ×5, support timeline, xyz offsets mm. playback.json range m/min-max support count; sway design choice.
