# Build a starting rig from measured landmarks

Correct existing hierarchy (`new --template blank`/[draft study](research.md)); fit cannot add/remove joints.

## Map a rest reference

Near-orthographic PNG; [measure](reference-measure.md) points incl baseline.
```sh
cp RECIPE.json seed.json
globberator reference measure --spec side-points.json > side.json
globberator rig fit seed.json --spec fit.json --out first
```
```json
{"mode":"construct","mirror":true,"views":[{"measurement":"side.json","baseline":["pelvis","chest"],"targets":{"fore_upper_L":"shoulder","fore_lower_L":"elbow"},"note":"Shoulder inferred inside ribs"}]}
```

Paths relative to mapping. First baseline point = same-name seed bone; projected seed span fixes scale across trials. Honor flipX; no perspective/tilt correction. Targets bone heads, not tips. Side Y/Z, front X/Y, top X/Z (+Z down PNG/up study plot: reflect rows/origin). Independent views recover depth; repeated axes equal average, unseen layout unchanged; mirror adds X-reflected opposite bone.

## Review before adding detail

- construct: spine stations incl sideways, mounts/segments in parent order; descendants follow unless measured. No absolute pivots; shared pairs need mirror; traced profiles [edit directly](trunk-frames.md).
- pivot: explicit centers, same sculpt; asymmetry/existing overrides. Draft cannot estimate skin-based centers.
first/fit.json: per-view pixel errors, ungrounded recipe target/null unseen axes; candidate.json. Single-view error measures projection only.
assembled:true: normal build once; afterAssembled, afterAssembledPixels, assemblyDelta (actual−draft recipe units except pixels). No refit/pinning/calibration/candidate change/gate. [Pivot controls](rig-controls.md#override-a-joint-pivot); cages shift calibration/pivots, fit uncaged for pre-cage.
study:"motion.json" ([study spec](research.md), clip/bones) → before/after/motion-study.svg; assembled checks actual construction, [study search](optimize.md) motion not rest centers.

## Review on the reference image

`globberator reference overlay --fit first/fit.json --image side.png --view side --out annotated.png`: exact reported target/prior/candidate, no refit; original PNG dimensions (old dimensionless reports remeasure/refit), repeated views zero-based source index. Frozen baseline/scale/origin/flip; unscaled image/legend below; named pixels visible/outside/missing. No report image path opened. Blue optional assembled pivot, not mesh/score.
[Motion fit](motion-fit.md): landmark_fit.json, camera + exact --time (e.g. --view front --time 0.5), no nearest-frame interpolation/invented observations
