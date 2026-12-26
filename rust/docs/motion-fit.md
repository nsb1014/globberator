# Fit 3D landmarks to motion

`globberator motion fit RECIPE --observations landmarks.json --out fitted` is an
optional numerical draft aid. It does not see images or infer anatomy. Fit one
existing direct-rest one-shot with explicit length and `ground:false`; use
`tracks:{ }` for a neutral prior. No contact-aware solve, procedural/copy
underlay, driven or chained overlapping rotations, loops, or partial-clip edit
yet. It never changes the rig or exports animation automatically.

Observations use **metres**, in `recipeWorld` (+X lateral, +Y up, +Z forward,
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
(`huberM`, default 0.04 m), and a warm start from the previous correction.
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
left unchanged. The route does not infer hidden joint rotation, long turns,
or camera motion from sparse positional evidence.
