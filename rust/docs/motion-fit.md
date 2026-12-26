# Fit landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted` is an
optional numerical draft aid. It does not see images or infer anatomy. Fit one
existing direct-rest one-shot with explicit length and `ground:false`; use
`tracks:{ }` for a neutral prior. No contact-aware solve, procedural/copy
underlay, driven or chained overlapping rotations, loops, or partial-clip edit
yet. It never changes the rig or exports animation automatically.

3D observations use **metres**, in `recipeWorld` (+X lateral, +Y up, +Z forward,
before the automatic floor lift). Set explicit positive
`scale.metersPerUnit` in the recipe. To use points from a game GLB, subtract
the actual floor shift from Y first (`groundShift * metersPerUnit` from its build report). Fitting uses a draft rig; exported
auto pivots and floor alignment may differ. An offset is in metres in the
bone's translation-only bind axes, not a surface pixel or an anatomical joint
frame. Zero offset observes the joint pivot.

Example (replace names and values with your rig and observations):

```json
{
  "units":"meters", "frame":"recipeWorld", "clip":"gesture",
  "interval":[0,1], "rotations":["shoulder","elbow"],
  "rootTranslation":true,
  "landmarks":{"tip":{"bone":"wrist"},"outer":{"bone":"wrist","offsetM":[0.02,0,0]}},
  "samples":[
    {"time":0,"points":{"tip":{"position":[0.2,0.6,0.1]},"outer":null}},
    {"time":0.65,"points":{"tip":{"position":[0.25,0.45,0.12],"confidence":0.8}}},
    {"time":1,"points":{"tip":{"position":[0.22,0.55,0.18]}}}
  ]
}
```

## Calibrated image observations (optional)

If fixed cameras are already calibrated, supply image landmarks instead of
3D points. Do not mix the two modes or ask the fitter to estimate a camera.
Camera origins and the skeleton are in the same `recipeWorld` metres. The
explicit right/down/forward vectors are unit and mutually perpendicular;
**right × down = forward** (camera looks along forward, image coordinates
increase right and down). Intrinsics are pixels; use perspective `fx`, `fy`
and `cx`, `cy`, or orthographic `pxPerM: [horizontal, vertical]` with
`cx`, `cy`. Every camera declares `imageSize: [width, height]`. This route
uses a fixed positive `nearM` (default 0.0001 m) for both projections.
A visible target whose projected joint is at or behind that plane is
invalid, not a target to silently omit. Supply a valid starting pose.

For example, one camera viewing a known action:

```json
{
  "units":"pixels", "frame":"recipeWorld", "clip":"gesture",
  "interval":[0,1], "rotations":["shoulder","elbow"],
  "landmarks":{"tip":{"bone":"wrist"}},
  "cameras":{
    "front":{"projection":"perspective","imageSize":[1280,720],
      "originM":[0,0,3],"right":[1,0,0],"down":[0,-1,0],"forward":[0,0,-1],
      "fx":900,"fy":900,"cx":640,"cy":360}
  },
  "samples":[
    {"time":0,"views":{"front":{"tip":{"position":[680,180],"sigmaPx":2}}}},
    {"time":0.65,"views":{"front":{"tip":{"position":[700,218],"sigmaPx":3,"confidence":0.8}}}},
    {"time":1,"views":{"front":{"tip":null}}}
  ]
}
```

For `units:"normalized"`, positions are **u/width, v/height**, not NDC or
coordinates centered at the principal point. Intrinsics and required
`sigmaPx` remain pixels. Supply one or more named views at the same sample
time when observed; absent views/landmarks or zero confidence are unmeasured.
The objective is confidence-weighted pixel residual divided by `sigmaPx`,
with Huber threshold `huberSigma` (default 3; not `huberM`).
At most four cameras and 8192 camera-landmark-time slots are allowed, in
addition to the existing total fitting work limits.

The report gives raw confidence-weighted pixel RMS/max and normalized sigma
RMS overall, by view and by landmark, plus the supplied/effective camera
calibration. A local rank estimate is not a 3D reconstruction: a single
view can leave depth and twist unobservable, and even two views can be
degenerate. Zero-weight observations do not count toward rank or error.
Interpolated midpoint pixels are not independently measured targets; an
unavailable before/after projection there is reported separately with null
residual and measured counts/weights for each side. Observed-time invalid
projections are still errors. There is no video decoder, tracking, camera fitting, or automatic anatomy.

## Shared fitting behavior

Missing, null and zero-confidence landmarks carry no target. Confidence is
0–1, default 1. Times are seconds, increasing and inside the clip;
`interval` must currently equal its full duration. Select only rotations
to change; root translation is optional, starts at zero, and uses ordinary
`rootMotion` rows (existing yaw travel is not editable by this route).
Unselected direct tracks and other independent clips remain as authored.
A source clip shared by another copy, contact intent, correction rows or
unmodeled dynamic/attachment interactions are refused rather than overwritten.

The deterministic damped fit uses all visible mapped points at each time,
joint constraints, a small authored-pose prior, robust residual weighting
(`huberM` for 3D, default 0.04 m; `huberSigma` for calibrated views), and a warm start from the previous correction.
It is not a global temporal optimizer. It accepts 1–128 samples, 1–32
landmarks, at most 48 selected DOFs, up to 40 iterations per sample
(`iterations`, default 24), and limits total skeleton and normal-equation work.

The output directory contains `landmark_fit.json` and, if selected joint
limit checks hold on the recorded draft keys and midpoints, ordinary
`recipe.json`. The residuals are evaluated by reparsing and recording that
candidate; midpoint targets are interpolated, not independently measured.
Rank estimates and active limits show ambiguity, not proof of a unique
solution. An infeasible landmark remains a residual, not a stretched bone.
Inspect error per landmark and time. Confirm actual exported motion and skin,
using ordinary preview, normal-speed playback and full checks before delivery.

Selected rotations with no visible descendant or off-pivot landmark on that
bone are explicitly listed as unobserved and their original tracks are kept
as written. Root translation with observations only at time zero is likewise
left unchanged. For a partially observed control, a time with no affected
positive-confidence point in any calibrated view does not create an interior
key: continuous interpolation spans the gap, with warm history from its last
observation. Unobserved endpoints retain the authored boundary pose or root
path value (root travel at zero stays locked). The report lists unobserved
times per control; these interpolated gaps are not measured residuals. Null
and zero confidence have the same effect. The route does not infer hidden
joint rotation, long turns,
or camera motion from sparse positional evidence.

For noisy target points, use the optional `poseWeight` and `warmWeight`.
For **metre observations** they default to 0.0001 each (range 0–1).
For **calibrated image observations** they default to 4 each (range 0–100).
They weight the authored pose and the
previous observed correction of that control, respectively. Rotation differences are in
radians, root translation differences in multiples of the rig reference
length. The fit reports that length in metres (the rest skeleton's
bounding-box diagonal, excluding the scene root, or twice the largest mapped
offset if larger). In metre mode the weights multiply its squared length,
so they scale with the physical rig; the robust data residual is the
confidence-weighted sum of squared metre residuals with Huber falloff.
Image residuals already use sigma-squared cost, so the image prior weights
are dimensionless in that cost. The default 4 is the metre default converted
using a nominal reference uncertainty of 0.005 reference lengths
(0.0001 / 0.005²), not an inferred camera noise estimate. Supplied
`sigmaPx` and confidence weight only the image data; increasing sigma does
not lower its prior penalty. More or more reliable observations can exert
more influence. Increase these weights for noisy or
weakly observed points, or supply a better authored prior; do not mistake a
low point residual for a reliable twist or natural motion. Warm-start
regularization is sample-local, not a velocity penalty or a global temporal
solve. The advisory report measures each fitted bone's maximum change from
the prior and peak angular speeds on the actual recorded local channels
(keys and midpoints); these are measurements, not quality gates.

An ordinary tail's default follow-through is inactive in this direct
one-shot route and does not block fitting. Explicit dynamics that would
run during this one-shot are named and refused rather than ignored.
