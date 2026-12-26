# Build a starting rig from measured landmarks

Choose the hierarchy first. Start with `globberator new --template blank` or an existing recipe
with the right joints and parent relationships. Check the joint names in
a [draft study](research.md). If a joint is missing or an extra hinge
causes a bend, edit the chain before fitting. Moving points cannot fix
the hierarchy.

## Map a rest reference

Use a level, nearly orthographic image. [Measure the PNG](reference-measure.md)
and save its JSON output. For example, use named landmarks `hip`, `rib`,
`shoulder` and `elbow`, setting the measurement baseline to
`["hip","rib"]`. For hidden centers, record the anatomical source or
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

The first measurement baseline point aligns with the first named bone.
The distance between the two points sets the pixel scale using the seed's
projected rest span. Both anchors refer to the original seed. Choose stable
landmarks and avoid using the span being fitted as the scale. The fitter
keeps the camera axes fixed. It honors `flipX` for mirrored photographs.
Perspective and tilted cameras require separate correction.

Each target maps a **bone head** to a named point. A paw pivot belongs
at its attachment, for instance. A toe tip would place it too low.
A side view measures Y and Z. A front view measures X and Y. A top view
measures X and Z, with positive Z down the PNG as in `reference measure`.
For a top-view motion study, positive Z points up on the plot, so vertically
reflect top-view image rows and their origin before using them as study
observations.

Add a second entry to `views` for depth. Each view needs its own visible
calibration span. A front view could use the two shoulder centers.
Repeated coordinates contribute equally to that axis. Unobserved axes
inherit the layout. With `mirror`, each observation also contributes to
the opposite paired bone with reflected X. Inspect disagreements before
accepting the average.

## Review before adding detail

- `construct` edits spine stations, limb mounts and segment vectors in
  parent order. Descendants follow a moved joint unless separately
  measured. Use it on a seed without absolute pivot overrides, with
  `mirror` enabled for shared paired limbs. Traced body profiles need
  direct profile edits. Spine stations move sideways as well
  ([trunk frames](trunk-frames.md)).
- `pivot` sets explicit joint centers on an existing sculpt. It leaves
  the construction geometry alone. Use it for asymmetric adjustments
  or for an existing recipe with absolute pivots. Recheck the assembled
  rig because the draft cannot estimate centers from skin weights.

Open `first/fit.json` and compare the errors in pixels per view.
`target` uses ungrounded recipe coordinates. A null axis was unseen in
that view. Large errors can indicate conflicting observations. A zero
error in one view leaves depth, placement inside the mesh and deformation
unresolved. The editable result is `first/candidate.json`. Use a fresh
directory for each trial.

For an optional actual check of the starting construction, add
`"assembled": true` at the top level of the fit specification. This
assembles the fitted candidate once under its normal recipe/default
geometry settings and reports `afterAssembled`, `afterAssembledPixels`
and `assemblyDelta` (actual minus draft; recipe units except the pixel
residual). The baseline, target and candidate recipe are unchanged.
Automatic skin-based pivot centering can shift the actual fitted root
away from the draft location; the extra values show this without
automatically pinning or fitting it again. If an intentional pin is
needed, use the existing [pivot controls](rig-controls.md#override-a-joint-pivot)
after examining the skin and actual joint. Cage reshaping may change both
the draft used for calibration and the actual inspected pivot after placement;
fit on an uncaged working recipe if you need recipe-space centers before the
cage. This is not a pass/fail gate.

To play the same motion before and after fitting, add a top-level
`"study": "trot.json"` to the mapping. For the quadruped seed,
`trot.json` can start with the following study.

```json
{
  "clip": "trot",
  "view": "side",
  "origin": "pelvis",
  "scale": ["pelvis", "chest"],
  "segments": [
    {"name": "upper arm", "from": "fore_upper_L", "to": "fore_lower_L"},
    {"name": "forearm", "from": "fore_lower_L", "to": "fore_pastern_L"}
  ]
}
```

Compare `before/motion-study.svg` and `after/motion-study.svg` under
the fit directory. Add [observations at known phases](research.md) to
refine a draft with a bounded [study search](optimize.md). Reserve
other phases for review. Before accepting, run the assembled study,
check the original anatomy targets and inspect the mesh from another view.

```sh
globberator study first/candidate.json --spec trot.json --out assembled
globberator anatomy validate first/candidate.json
globberator render first/candidate.json --clip trot --views side,front --frames 12 --out review
```


## Review on the reference image

Optional: draw the exact reported target, prior and evaluated candidate joint
locations over the original PNG, without fitting again:

```sh
globberator reference overlay --fit first/fit.json --image side.png --view side --out annotated.png
```

Use the original image with its recorded pixel dimensions, not a crop or
resize. For repeated rest view names use the zero-based source index. Older
measurement files missing their size need a fresh `reference measure` and
fit report. The overlay uses the saved baseline, scale, origin and flip,
not a new camera. The image stays unscaled with an annotation legend beneath
it; the command also reports each named point's pixel and visible, outside or
missing status. No image path in the report is opened. For an optional
assembled rest report, the blue point shows the actual measured assembled
pivot under that same frozen image calibration. A draft point is not an
assembled mesh or an acceptance score.

For calibrated [motion fitting](motion-fit.md), use its saved
`landmark_fit.json`, the camera name and the exact observed sample time:
`--view front --time 0.5`. No interpolated midpoint or nearest frame is used;
a missing observation is not invented. A low pixel error in one view does
not establish depth; use two independent calibrated views when depth matters.
