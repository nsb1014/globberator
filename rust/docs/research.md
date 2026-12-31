# From observations to an animated asset

`study`: projected skeleton motion vs observation. Numeric 2D/3D timed [motion fit](motion-fit.md);
rest [reference compare](reference-compare.md).

## Build the evidence before choosing controls

Cycle [a,b], phase=(t-a)/(b-a); slowed footage preserves order not cadence. Optional
research links source/question/control/disconfirming views.
[Anatomy](anatomy.md), [poses](rig-pose.md), [controls](motion-controls.md).

## Preview the skeleton first

[Rest seed](rig-fit.md); study --draft skips clay/skin, honors explicit pivots,
ground from authored contacts/lowest layout joint, no auto pivot centering/mesh contacts.
Assembled: omit --draft, fresh out. MCP study: recipe/spec/out, bool draft.

## Compare the projected motion

```sh
globberator study RECIPE --spec STUDY.json --out DIR
```
No references: no score. `globberator help study`.

### Specify the comparison

- clip, view side[-Z,Y]/front[X,Y]/top[X,Z], right/up positive; mirror side
  source preserving anatomical sides.
- origin bone subtracted each frame; scale two bones' projected rest span;
  segments name/from/to bones.
- references: source, phase0–1, points keyed by bone (origin-relative rest spans), note ambiguity.
  Raw pixels origin pair + positive scale px/rest span: subtract origin/divide scale/flip Y.
  Fixed camera calibration; posed rescaling erases foreshortening. Mirrored hip[467,633]→chest[286,641],188px/span
  =[-181/188,-8/188]; toes≠paw pivots above.

## Review and revise

motion-study.svg/motion-study.json: rows independent scales; degrees down→right,
paired wings opposite front-view signs possible; zero length undefined; ±180° wrap.
delta prediction−observation; meanDistance averages observed point distances
in rest spans (dense frames count more), origin anchors lines, excluded score/count; null=no other points.
Shared joint shifts→parent; matching skeleton buckled skin→weights/blend.
Moving origin hides travel; single projection hides depth; unobserved transitions unscored. [Study objective](optimize.md).
