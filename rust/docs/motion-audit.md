# Audit an exported clip

## Feet, joints and the ground: `motion audit`

`globberator motion audit GAME.glb --recipe RECIPE`. [Inspect](inspect.md) draws visual witnesses. `globberator help motion audit` gives arguments.

Feet are identified by `groundSupports` (generated leg roles, terminal heel/toe patches, central supports). Older or external files need usable footfalls or paired markers. Hand, prop or unknown sockets are not feet. An explicitly grounded clip without feet gives `clean:null` and `unmeasuredSupportClips`. In-place stride and speed are unknown; root travel is measured. A legless body can pass the separate floor check. [Mark a foot](skeleton.md#mark-a-foot).

A matching recipe supplies chain and hinge intent from exported bind and recipe skeleton; no clay rebuild. Conflicts are still checked. The report names dense fallback for an unmatched bind or skin hold validation. A missing requested hinge gives `clean:null`; `unmeasuredRecipeChains` names clip, chain, joint and missing joints. Measured findings remain.

Samples include keys, midpoints, plant and release events. Findings name clip, chain and interval in seconds.

| Kind | Meaning |
|---|---|
| `slip` | Planted drift above 2% of body height; stance wraps loops. In-place uses speed × time added to travel space, root uses world space. World slips report ratio and direction in againstRoot. |
| `doubledRoot` | Two or more planted supports move with the root (cosine above 0.9, 0.6–1.4 times its travel). Reports ratios, minimum cosine and pelvis motion relative to root. One support stays slip with hypothesis. |
| `reversedAxis` | Bend against rest reference for more than one sample; peak and interval. |
| `jointLimit` | More than 8 degrees over the limit. |
| `keyPenetration` | LOD0 below floor; one finding per run of keys with deepest key, depth and dominant chain. |
| `betweenKeyCrossing` | Clear surrounding keys, midpoint below floor; dominant chain. |
| `conflict` | Recipe ambiguity in writes, even if build refuses. |

`strides` measures travel per cycle in metres and recipe units, from root translation or in-place planted speed.

## Check deformation on every LOD: `motion deform`

`globberator motion deform GAME.glb --bones a,b --against BEFORE.glb`. Every key at every detail level measures triangle area scale √(A/A₀) by owning bone. Returns `p99Stretch`, `p01Compression`, extremes and worst clip/time. With `--against`, `weightChange` matches rest vertex positions and gives changed vertices and summed weight change per bone. Simplification depends on weights, so an LOD0 repair may worsen coarser levels. `corrections` lists supported paint, diffusion, twist and [shapes](mend.md). Auxiliary bones are unsupported, with reason.

## Diagnose one fault and measure one edit

`globberator motion deform GAME.glb --diagnose DIR --recipe RECIPE`. The highest bone p99 is selected (LOD0 by default). Diagnosis gives clip, time, detail level, bone and chain; rest sphere, triangle count and weights; adjacent keys with region p95 above half the peak excess; previous, worst and next p95. Five crops share one camera: marked rest, weight overlay and three posed stretch heat images with bone path.

Heuristics measure median edge-weight change against rest, median rest triangle aspect relative to all triangles in the detail level, and motion (rotation from rest, maximum adjacent-key step and axis or limit findings). `likely` is the highest score; `control` suggests skin.paint or mend for far bends with sound weights. Advisory only.

`--like DIR/diagnosis.json` repeats the same clip, keys, detail level, region and camera. It reports before, after, change, and `maxTimeShift`. Repeat after undo to verify.

## Body transfer on a gait

`globberator inspect RECIPE --glb GAME.glb --clips trot --out DIR` saves `body-N.png` per clip: front and side pelvis and chest paths with drift removed and magnified five times, support timeline and xyz offsets in millimetres. `playback.json` reports ranges in metres and minimum/maximum support count. Sway is a design choice.
