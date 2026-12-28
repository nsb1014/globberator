# From observations to an animated asset

A targeted study turns reference footage into screen-space poses, timing and
an editable skeleton draft. Compare the predicted motion with observations
using `study`; to fit actual timed landmarks numerically, use
[motion fit](motion-fit.md) (calibrated 2D or 3D observations). Rest silhouette
measurements are a different tool: [reference compare](reference-compare.md).

## Build the evidence before choosing controls

Choose evidence for the question: a silhouette for proportions, anatomy for
hidden pivots, a complete action cycle for timing. Use the brief and style
references; note proxy species, fictional choices and conflicting sources.
Record visible landmarks separately from inferred joints; omit uncertainty
from numerical fits. Keep original source/link, usage terms, view, cropping,
mirroring and retiming in the project as useful context.

For a gallop, follow when the trailing hock comes under the hip and what the
forepaws and shoulders do. Mark a repeatable event, e.g. a footfall, then its
next occurrence on the same side. For a cycle from a to b, phase is
`(t - a) / (b - a)`. Note support, reversals, reach, recovery and speed;
slowed footage preserves event order but can mislead about cadence.

A study's optional `research` object can connect sources to questions,
controls and views that would disprove a change. Use
[rest proportions](anatomy.md), [rig poses](rig-pose.md) and
[motion controls](motion-controls.md) as needed.

## Preview the skeleton first

[rig fit](rig-fit.md) maps measured rest landmarks onto an editable seed.
Once the layout and clip exist, preview the difficult poses without meshing:

```sh
globberator study RECIPE --spec STUDY.json --draft --out DIR
```

Draft skips meshing and skinning, honors explicit pivots and estimates ground
from authored contacts or the lowest layout joint. Automatic pivot centering
and mesh-derived foot contacts aren't reproduced. Repeat without `--draft`
in a separate directory for assembled motion before fitting. The MCP
`study` tool takes `recipe`, `spec`, `out` and optional boolean `draft`.

## Compare the projected motion

```sh
globberator study RECIPE.json --spec STUDY.json --out out/study
```

Without `references` the study shows predicted motion without scoring it.

### Specify the comparison

- Select the actual `clip`. Set `view` to `side` for [−Z, Y], `front` for
  [X, Y] or `top` for [X, Z]. Positive screen coordinates point right and up.
  Mirror a right-facing source for the left-facing side view, keeping anatomical
  left/right consistent.
- Choose an `origin` bone visible throughout: its current position is subtracted
  each frame. Choose two `scale` bones with a large visible projected **rest**
  separation. Each `segments` entry has a `name`, `from` and `to` bone;
  adjacent joints isolate a bend.
- Each optional reference needs `source`, `phase` from 0 to 1 and `points`
  keyed by bone name, with coordinates relative to the moving origin, in rest
  spans. Record ambiguity in `note`. For raw pixels, provide that reference's
  `origin` pair and positive `scale` in pixels per rest span. The tool
  subtracts origin, divides by scale and flips image Y. Keep one calibration
  for a fixed camera; rescaling to posed length erases foreshortening.
- A mirrored hip [467, 633] and chest [286, 641] at 188 pixels per rest span
  give a chest target [−181/188, −8/188]. Don't map the visible toes to
  the rig's paw pivots above them: they are different landmarks.

## Review and revise

Open `motion-study.svg` and corresponding phases in `motion-study.json`.
Angles start at screen down and increase toward the right; compare degree
labels, since rows use independent vertical scales. Synchronized left/right
wings can have opposite signed front-view angles. Zero projected length has
no angle; +180° to −180° can be wrapping.

Each point's `delta` is prediction minus observation. `meanDistance` averages
observed point distances in rest spans (densely marked frames count more).
The origin anchors reference lines but contributes neither distance nor count;
null score means no other points were observed.

Check camera, calibration, phase and limb identity before changing motion.
Several joints shifting together suggest inspecting their common parent;
a matching skeleton with buckled silhouette suggests weights or blending.
For a bounded [study objective](optimize.md), keep calibration and phases
fixed, save a separate study if evidence changes, and reserve some phases to
compare on both original and candidate. Lower fitted error can hide a bad
transition.

A moving origin hides world travel and one projection hides depth. Inspect
the actual mesh between observations, across the loop seam and from another
angle for foot contact and clearance. Save useful studies and tradeoffs
locally (e.g. `.globberator/studies/`).
