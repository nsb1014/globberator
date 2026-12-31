# Find where a clip clips, pinches or tears

`globberator inspect RECIPE --out review --clips walk --top 4`. inspect.png: whole animal + close-up per finding; inspect.json clip/peakTime (s)/location; exported overlap: metres, witness pair/lod/mesh; dense ground/strain/fold recipe coordinates. --top 1–12 rows, all overlapFindings ranked as check.

| Mark | Meaning |
|---|---|
| Ring | Measured location even occluded |
| Pink | Strain patch |
| Orange/blue | Implicated parts in context (dark shade = dark skin) |
| Magenta dots | Export witness through skin, not intersection surface |
| Red dots | Below-floor vertices, recipe y=0 |

No invented witness; dense ring may lack dots. Local reveal preserves intervening skin. "Not proof of a collision": ray left separate patch, second bone may be unrelated. Colors not extra test. Export witnesses at named LOD/time, no appearance bake; deeper contact [touch](touch.md). Shape/pose/weights/pivot/skin fixes: [review](review.md#look-closer-at-one-thing), [limb shape](limb-shape.md), [pads](pads.md), [weights](rig-controls.md#refine-the-weights).

## What counts as a finding

Strain ≥4 triangles, <0.5 area or >1.7× length; warning 0.3 area or 2.5× length; every key. Ordinary overlap exactly [check](check.md) scope/threshold/intent. Ground/declared fold dense 15Hz, ≥6 samples + one-shot endpoint, floor threshold one voxel; fold own limit/separate-ray. Rest fused skin check; isolated range [rom](rig-pose.md), no clip. Top declared violations then advisory; sample times in report; no events → rest image, not coverage proof.

## Declare intentional deformations

```json
"expectations":{"deformations":[{"clip":"tuck","bone":"paw_L","kind":"fold","region":{"center":[0.1,0.04,0.2],"radius":0.025},"limit":0.008}]}
```

Dense only, clip/bone and center from inspect.json restAt (recipe units, build report metres). compression = area share lost [0,1); stretch = length multiplier ≥1; fold = depth m. Within limit expected; exceeding fails requested applicable diagnostic. Checks even below ordinary thresholds; lowest overlapping limit wins; fold never excuses actual contact/floor. `declaredDeformations.rules` passed/failed/not tested: compression/stretch need stretch, fold overlap; missing clip/sampler → null unless other failure. No matching violating event at samples ≠ qualifying geometry everywhere or clearance between. Count entire clip. Stricter/earlier equal-limit overlapping rule retains peak that cannot settle another region → latter not tested. evidenceEvent saved events index.

## What `check` measures in the file

Full saved report; printed behavior clip/joint/foot/time/coverage. 

- `gates.behavior.clips`: apparent planted slip warns (any clip), bendLimits, loop jumps, stiff trunk. Loop fails endpoint difference >0.1% height or >0.1°; joint >0.1° over limit. Explicit ground planted slide/sink fails; absent marked feet unmeasured, separate floor still judged ([mark foot](skeleton.md#mark-a-foot)).
- `detail.wholeMeshGround`: all skin/all LOD keys+midpoints only; dips between samples missed, watch the clip too. Fails 3 points >3mm under; off-ground skipped, unspecified warns ([ground intent](motion-controls.md#say-when-a-clip-is-on-the-ground)).
- `diagnostics.deformation/clipping`: dense strain/ground/declared fold and [exported overlap](check.md) on built clips.
- `game.deformedContacts`: advisory vertical weighted-surface minimum/marker gap per foot/LOD, not horizontal slip. terminalHostProxy may include ankle, not fitted sole; heel/sole/toe unchanged, dedicated tip subtree. denseVertices before/vertices after simplification, >50% dominant weight. <3 unavailable (dense vs LOD cause); no grounded sample notApplicable, printed deformedContactsNotApplicable count, all rows saved. Excludes dense-only/foreign recipe-less; none alters marker/floor gates.
