# Build a starting rig from measured landmarks

Fit requires correct hierarchy: `globberator new --template blank` or existing rig; names via [draft study](research.md). Fitting positions cannot add/remove joints.

## Map a rest reference

Use level near-orthographic PNG; [measure](reference-measure.md) `pelvis`, `chest`, `shoulder`, `elbow`; baseline `["pelvis","chest"]`. Record source/inference for hidden centers.

```sh
cp RECIPE.json seed.json
globberator reference measure --spec side-points.json > side.json
globberator rig fit seed.json --spec fit.json --out first
```

`fit.json`: measurement/study paths relative to mapping.

```json
{
  "mode": "construct",
  "mirror": true,
  "views": [{
    "measurement": "side.json",
    "baseline": ["pelvis", "chest"],
    "targets": {"fore_upper_L": "shoulder", "fore_lower_L": "elbow"},
    "note": "Shoulder center estimated inside the rib contour"
  }]
}
```

First baseline point aligns to same named seed bone; projected seed span fixes pixel scale for all trials. Use independent stable baseline; honor `flipX`, correct perspective/tilt separately.

Targets are **bone heads**, not toe/head tips. Side Y/Z, front X/Y, top X/Z (+Z down PNG, up study plot: reflect rows/origin). Independent calibrated views recover depth; repeated axes average equally, unseen axes retain layout. `mirror` adds opposite bone reflected in X.

## Review before adding detail

- `construct`: change spine stations (including sideways), mounts and
  segment vectors in parent order; descendants follow unless measured.
  No absolute pivot overrides; shared pairs need `mirror`. Traced profiles
  require [direct profile edits](trunk-frames.md).
- `pivot`: set explicit centers without changing the sculpt; useful for
  asymmetric fits or existing pivot overrides. Draft fitting cannot estimate
  skin-based actual centers.

`first/fit.json`: per-view pixel errors, ungrounded recipe `target` (null unseen axes). Zero single-view error proves neither depth, skin placement nor deformation. Candidate: `first/candidate.json`.

`"assembled":true` builds once at normal settings: `afterAssembled`, `afterAssembledPixels`, `assemblyDelta` (actual minus draft, recipe units except pixels) expose skin-based centering shifts without refitting/pinning or changing calibration/candidate. Not a gate. [Pivot controls](rig-controls.md#override-a-joint-pivot); cages shift calibration/pivots, fit uncaged for pre-cage centers.

`"study":"motion.json"` ([study spec](research.md), existing clip/bones) produces `before/motion-study.svg` and `after/motion-study.svg`. Assembled study checks actual construction; [study search](optimize.md) refines motion, not rest centers.

## Review on the reference image

Overlay exact reported target/prior/candidate joints without refitting:

```sh
globberator reference overlay --fit first/fit.json --image side.png --view side --out annotated.png
```

Original PNG dimensions required; repeated views use zero-based source index. Old measurements without dimensions need remeasure/refit. Frozen baseline/scale/origin/flip; unscaled image, legend below, named pixels and visible/outside/missing status. No image path from report opened. Blue = optional assembled pivot, not mesh/score.

For [calibrated motion fit](motion-fit.md), use saved `landmark_fit.json`,
camera name and exact sample time (e.g. `--view front --time 0.5`).
No nearest-frame interpolation or invented observations; two independent calibrated views help resolve depth.
