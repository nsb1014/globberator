# Audit an exported clip

Measures actual serialized GLB motion and skin; [inspect](inspect.md) draws findings.

## Feet, joints and the ground: `motion audit`

```sh
globberator motion audit GAME.glb [--recipe RECIPE] [--clips a,b] [--out FILE]
```

`check`/audit identify feet via `groundSupports` (generated leg roles, authored terminal heel/toe patches, central supports). Older/external files: usable footfall events or paired heel/toe markers only; hand/prop/unknown socket not a foot. Explicit grounded clip with no marked feet: `clean:null`, `unmeasuredSupportClips`; in-place speed/stride unmeasured, root travel still measured. Separate whole-mesh floor check can pass even for legless body. [Mark custom feet](skeleton.md#mark-a-foot).

Matching recipe: chain names/hinge intent from exported bind + recipe skeleton, no clay rebuild; recipe conflicts still checked. Dense fallback (reported) for unmatched verified bind or skin hold requiring dense validation. Missing requested hinge chain: `clean:null`, `unmeasuredRecipeChains` gives clip/chain/joint/missing joints; measured findings kept. Null is incomplete, not clearance.

Keys, midpoints, plant/release events; findings name clip, chain, interval (s).

| Kind | Meaning |
| --- | --- |
| `slip` | Planted drift >2% body height in stance window, loop-wrap; travel space adds speed × t for in-place, world for root motion |
| `doubledRoot` | ≥2 planted supports travel with root (cosine >0.9, 0.6–1.4× distance). Reports ratios/min cosine/pelvis relative motion in window. One support stays slip with `hypothesis`; world slips give ratio/direction under `againstRoot` |
| `reversedAxis` | Bend past rest against reference for >1 sample; peak/interval |
| `jointLimit` | Bend >8° past authored limit |
| `keyPenetration` | LOD0 below floor at keys; one finding per run with deepest key/depth/dominant bone chain |
| `betweenKeyCrossing` | Both keys clear, midpoint below floor; dominant bone chain |
| `conflict` | Recipe ambiguous op/track writes, even if build refuses |

`strides`: travel/cycle in metres and recipe units (root translation or in-place planted speed).

## Check deformation on every LOD: `motion deform`

```sh
globberator motion deform GAME.glb [--clips a,b] [--bones a,b] [--against BEFORE.glb] [--out FILE]
```

Each key/all LODs; owning bone's triangle area scale √(A/A₀), `p99Stretch`, `p01Compression`, extremes, worst clip/time. `--against`: `weightChange` matches vertices by rest position (simplification depends on weights), gives changed vertices and summed change/bone. `corrections`: paint/diffusion, twist distribution, [corrective shapes](mend.md) supported; auxiliary bones not supported (reason). LOD0 repair can worsen lower LOD.

## Diagnose one fault and measure one edit

```sh
globberator motion deform GAME.glb --diagnose DIR [--recipe RECIPE] [--clips a,b] [--bones a,b] [--lod N]
globberator motion deform EDITED.glb --diagnose DIR2 --recipe EDITED.json --like DIR/diagnosis.json
```

`--diagnose`: max p99 stretch on bone's triangles, LOD0 default. `DIR/diagnosis.json`: worst clip/key/time/LOD/bone/chain; surrounding keys where region p95 stays above half peak excess; rest-space sphere, triangle count/weight mix; previous/worst/next p95. Five same-camera crops: marked rest, weight overlay, previous/worst/next posed stretch heat + bone path.

Heuristics: weights = median bone weight change over region edges vs rest; geometry = median rest triangle aspect vs whole LOD; motion = bone rotation from rest/max key-to-key step, reversedAxis/jointLimit on chain. `likely`: highest score; `control`: starting skin.paint stroke for weights or mend for far bend with sound weights. Advisory, not gate.

`--like` repeats clip/keys/LOD/region/camera on new export; before/after/change of stretch, `maxTimeShift` if keys moved. Repeat after undo to verify recovery.

## Body transfer on a gait

`globberator inspect RECIPE --glb GAME.glb --clips trot --out DIR`: `body-N.png` per clip, front/side pelvis/chest paths drift-removed ×5, support timeline + lateral/vertical/forward offsets (mm). `playback.json`: path ranges (m), min/max support count. Sway is design choice.
