# Build a starting rig from measured landmarks

Fit requires the correct existing hierarchy (`new --template blank` or [draft study](research.md)). It cannot add or remove joints.

## Map a rest reference

Use a near-orthographic PNG. [Measure](reference-measure.md) points including the baseline.
```sh
cp RECIPE.json seed.json
globberator reference measure --spec side-points.json > side.json
globberator rig fit seed.json --spec fit.json --out first
```
```json
{"mode":"construct","mirror":true,"views":[{"measurement":"side.json","baseline":["pelvis","chest"],"targets":{"fore_upper_L":"shoulder","fore_lower_L":"elbow"},"note":"Shoulder inferred inside ribs"}]}
```

Paths are relative to the mapping file. The first baseline point aligns with the same-named seed bone; its projected seed span fixes scale across trials. Honor `flipX`. Fit does not correct perspective or tilt. Targets are bone heads, not tips. Side uses Y/Z, front X/Y, top X/Z. Top +Z points down in PNG and up in the study plot, so reflect rows and origin. Independent views recover depth. Repeated axes are averaged equally; unseen axes retain their layout. `mirror` adds the X-reflected opposite bone.

## Review before adding detail

- `construct`: changes spine stations including sideways position, mounts and segments in parent order. Descendants follow unless measured. No absolute pivots. Shared pairs require `mirror`; [edit traced profiles directly](trunk-frames.md).
- `pivot`: changes explicit centers without changing the sculpt, including asymmetric fits or existing overrides. Draft cannot estimate skin-based centers.
`first/fit.json` records pixel errors per view and ungrounded recipe `target` values (null for unseen axes). The candidate is `candidate.json`. Single-view error measures projection only.
`assembled:true` builds once at normal settings and reports `afterAssembled`, `afterAssembledPixels` and `assemblyDelta` (actual minus draft, in recipe units except pixels). It does not refit, pin joints, change calibration or candidate, or impose a gate. [Pivot controls](rig-controls.md#override-a-joint-pivot). Cages shift calibration and pivots; fit uncaged for pre-cage centers.
`study:"motion.json"` ([study spec](research.md), clip and bones) produces `before/motion-study.svg` and `after/motion-study.svg`. Assembled mode checks actual construction; [study search](optimize.md) changes motion, not rest centers.

## Review on the reference image

`globberator reference overlay --fit first/fit.json --image side.png --view side --out annotated.png`: draws the exact reported target, prior and candidate without refitting. Use original PNG dimensions; old reports without dimensions require remeasurement and fitting. Repeated views use zero-based source indices. Baseline, scale, origin and flip are frozen. The image is unscaled with a legend below. Named pixels are marked visible, outside or missing. No image path from the report is opened. Blue is an optional assembled pivot, not a mesh or score.
[Motion fit](motion-fit.md): uses `landmark_fit.json`, camera name and exact `--time` (e.g. `--view front --time 0.5`). No nearest-frame interpolation or invented observations.
