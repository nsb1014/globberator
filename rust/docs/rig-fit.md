# Build a starting rig from measured landmarks

Choose the hierarchy first. Start with `globberator new --template blank` or an existing recipe
with the right joints and parent relationships. Check the joint names in
a [draft study](research.md). If a joint is missing or an extra hinge
causes a bend, edit the chain before fitting. Moving points cannot fix
the hierarchy.

## Map a rest reference

Use a level, nearly orthographic image. [Measure the PNG](reference-measure.md)
and save its JSON output. For example, label the hip and rib landmarks `pelvis` and `chest`
(to match seed bones), plus `shoulder` and `elbow`. Use the baseline
`["pelvis","chest"]`. For hidden centers, record the anatomical source or
inference. Keep all working files in the project's local study folder.

```sh
cp RECIPE.json seed.json
globberator reference measure --spec side-points.json > side.json
globberator rig fit seed.json --spec fit.json --out first
```

Use this mapping in `fit.json`. Measurement and optional motion study
paths resolve beside the mapping file.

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

The first baseline point aligns with the same named seed bone; the projected
seed span sets pixel scale. Calibration stays fixed to the original seed:
choose a stable span independent of the target being fitted. Honor `flipX`
for mirrored photos; correct perspective/tilt separately.

Targets map **bone heads**, not tips: map the paw attachment rather than toe,
neck center rather than head tip. Side measures Y/Z, front X/Y, top X/Z
(+Z down in a PNG). A top motion-study plot uses +Z up: reflect image rows
and origin. Add views with independent visible calibration spans to recover
depth; repeated axis observations average equally, unobserved axes retain
the layout. `mirror` adds the opposite paired bone with reflected X.

## Review before adding detail

- `construct`: change spine stations (including sideways), mounts and
  segment vectors in parent order; descendants follow unless measured.
  No absolute pivot overrides; shared pairs need `mirror`. Traced profiles
  require [direct profile edits](trunk-frames.md).
- `pivot`: set explicit centers without changing the sculpt; useful for
  asymmetric fits or existing pivot overrides. Draft fitting cannot estimate
  skin-based actual centers.

In `first/fit.json`, compare per-view pixel errors; `target` is ungrounded
recipe XYZ, null for unseen axes. Even zero error in one view cannot establish
depth, placement inside clay or deformation. Use `first/candidate.json`
and a fresh output directory per trial.

Optional top-level `"assembled": true` builds the fitted candidate once at
normal geometry settings. `afterAssembled`, `afterAssembledPixels` and
`assemblyDelta` (actual minus draft, recipe units except pixels) expose
automatic skin-based centering shifts without pinning/refitting or changing
calibration/candidate. Use [pivot controls](rig-controls.md#override-a-joint-pivot)
after examining actual skin if pinning is intentional. Cages can shift both
draft calibration and actual pivots; fit uncaged for pre-cage recipe centers.
This is not a gate.

To compare a declared clip before and after fitting, add `"study": "motion.json"`
to the mapping, using a [study spec](research.md) for that clip and the actual
bones. Compare `before/motion-study.svg` and `after/motion-study.svg`.
Run the assembled study to see the result after construction. A bounded
[study search](optimize.md) can refine an observed motion draft, distinct from
fitting rest centers.

## Review on the reference image

Optional: draw the exact reported target, prior and evaluated candidate joint
locations over the original PNG, without fitting again:

```sh
globberator reference overlay --fit first/fit.json --image side.png --view side --out annotated.png
```

Use the original PNG at recorded dimensions; repeated view names use
zero-based source index. Older measurements missing dimensions need fresh
measurement and fit. The overlay reuses saved baseline, scale, origin and
flip; image unscaled with legend below, named pixels and visible/outside/missing
status. No image path in the report is opened. Blue marks the optional actual
assembled pivot under frozen calibration, not a mesh or quality score.

For [calibrated motion fit](motion-fit.md), use saved `landmark_fit.json`,
camera name and exact sample time (e.g. `--view front --time 0.5`).
No nearest-frame interpolation or invented missing observations. Two
independent calibrated views help resolve depth.
