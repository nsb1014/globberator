# From observations to an animated asset

`study` compares projected skeleton motion with observations. For numerical
timed 2D or 3D landmarks, see [motion fit](motion-fit.md).
For rest views, see [reference compare](reference-compare.md).

## Build the evidence before choosing controls

For a cycle from a to b, phase is (t-a)/(b-a). Slowed footage preserves
event order, not necessarily cadence. Optional `research` links sources,
questions, controls and disconfirming views.
[Anatomy](anatomy.md), [poses](rig-pose.md), [controls](motion-controls.md).

## Preview the skeleton first

[Rest seed](rig-fit.md). `study --draft` skips clay and skinning, honors
explicit pivots and estimates ground from authored contacts or the lowest
layout joint. It omits automatic pivot centering and mesh-derived contacts.
Omit `--draft` and use a fresh output directory for the assembled version.
MCP `study` takes `recipe`, `spec`, `out` and an optional boolean `draft`.

## Compare the projected motion

```sh
globberator study RECIPE --spec STUDY.json --out DIR
```

Without references, there is no score. See `globberator help study`.

### Specify the comparison

- Select the `clip` and `view`: side [−Z,Y], front [X,Y], top [X,Z].
  Right and up are positive. Mirror side sources without swapping anatomical sides.
- The `origin` bone's position is subtracted every frame. `scale` is the
  projected rest span between two bones. Each `segments` entry has a
  `name`, `from` bone and `to` bone.
- Each reference has `source`, `phase` from 0 to 1, `points` keyed by bone
  (relative to the origin, in rest spans), and `note` for ambiguity.
  For raw pixels, supply an `origin` pair and positive `scale` in pixels per
  rest span. Subtract origin, divide by scale and flip image Y.
  Keep a fixed camera calibration; rescaling to posed length erases
  foreshortening. Mirrored hip [467,633] to chest [286,641] at 188 pixels
  per span gives [−181/188,−8/188]. Toes are not the paw pivots above them.

## Review and revise

`motion-study.svg` and `motion-study.json` report the study. The diagram's
rows have independent scales.
Angles are in degrees from down toward right. Paired wings may have
opposite signs in front view. Zero projected length has no angle;
±180° can wrap.

`delta` is prediction minus observation. `meanDistance` averages observed
point distances in rest spans; densely marked frames count more.
The origin anchors lines but contributes neither distance nor count.
A null score means there are no other observed points.

If several joints shift together, inspect their common parent. A matching
skeleton with buckled skin suggests weights or blending. A moving origin
hides world travel, and one projection hides depth. Unobserved transitions
are not scored. See [study objective](optimize.md).
