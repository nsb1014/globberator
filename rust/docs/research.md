# From observations to an animated asset

`study` compares predicted screen-space poses/timing with observations;
use a skeleton draft before assembling.
For numerical calibrated 2D/3D timed landmarks: [motion fit](motion-fit.md).
For rest silhouettes: [reference compare](reference-compare.md).

## Build the evidence before choosing controls

Phase of a repeatable event in cycle a–b: `(t - a) / (b - a)`. Slowed
footage preserves order, not necessarily cadence. Optional study `research`
links sources, questions, controls and disconfirming views.
See [rest proportions](anatomy.md), [rig poses](rig-pose.md),
[motion controls](motion-controls.md).

## Preview the skeleton first

[rig fit](rig-fit.md) maps measured rest landmarks to an editable seed.

```sh
globberator study RECIPE --spec STUDY.json --draft --out DIR
```

Draft skips meshing/skinning; honors explicit pivots and estimates ground
from authored contacts or lowest layout joint. It omits automatic pivot
centering and mesh-derived foot contacts. Repeat without `--draft` in a
separate directory for assembled motion before fitting. MCP `study`: `recipe`, `spec`,
`out`, optional boolean `draft`.

## Compare the projected motion

```sh
globberator study RECIPE.json --spec STUDY.json --out out/study
```

No `references`: prediction only, no score.

### Specify the comparison

- Actual `clip`, `view`: side [−Z,Y], front [X,Y], top [X,Z]; screen right/up
  positive. Mirror right-facing side sources without swapping anatomical sides.
- `origin`: bone visible throughout; subtract its current position each frame.
  `scale`: two bones with large visible projected rest separation.
  `segments`: `name`, `from`, `to` bone; adjacent joints isolate a bend.
- Each optional reference: `source`, `phase` 0–1, `points` keyed by bone,
  relative to moving origin in rest spans; ambiguity in `note`. Raw pixels:
  reference `origin` pair and positive `scale` (px/rest span). Subtract
  origin, divide by scale, flip image Y. Fixed camera = one calibration;
  rescaling to posed length erases foreshortening.
- Example: mirrored hip [467,633], chest [286,641], 188 px/rest span:
  chest target [−181/188,−8/188]. Don't substitute visible toes for paw pivots above them.

## Review and revise

`motion-study.svg`, `motion-study.json`: compare degree labels (rows have
independent vertical scales). Angle starts screen down, increases toward right;
synchronized left/right wings may have opposite front-view signs. Zero
projected length has no angle; +180° to −180° may be wrapping.

`delta` = prediction − observation; `meanDistance` averages observed distances
in rest spans, densely marked frames count more. Origin anchors lines but
contributes neither distance nor count; null score = no other observed points.

Check camera/calibration/phase/limb identity first. Several joints shift:
inspect common parent. Matching skeleton, buckled silhouette: weights/blending.
For bounded [study objective](optimize.md), freeze calibration/phases, save a
separate study when evidence changes, reserve phases for both versions.
Lower fitted error can hide bad transitions. Moving origin hides world travel;
one projection hides depth. Inspect mesh between observations, loop seam, and
another angle for contact/clearance. Save useful studies/tradeoffs locally
(e.g. `.globberator/studies/`).
