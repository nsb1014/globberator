# Inspect the rig before editing

`globberator rig inspect RECIPE --out DIR [--joints BONE,...] [--top 4] [--map-only]`

## Quick map for declaring motion

Map-only: assembled front/side/top rest clay, ≤24 selected joints/page; no sweep/weights. Orange undeclared rotation, plum unresolved, ink fixed/zero, teal range. Translation (default zero), scale (unit), slide/glide separate; no inferred/applied ranges.
`joint-map.json`: exact names/parent/owner/rest/limit/source, omitted labels/view, same revision as rig resolve. IDs topology-dependent; use names for [constraints](skeleton.md#constraints).

## Full inspection

| File (report key) | Contents |
|---|---|
| skeleton.png (`contactSheet`) | One-based head IDs, parent lines, orange selection; leader lines/other views, omitted dense labels; index incl root |
| clay.png (`claySheet`) | Unlabelled same mesh; both sheets ortho/same scale: front +X right/+Y up; side -Z right/+Y up; top +X right/-Z up |
| weights.png (`weightSheet`) | Selection order/row, own weights not descendants; blue 0/green .5/red 1; side camera on selected side |
| articulation.png (`articulationSheet`) | Fixed close-up/row, rest then ±bend/side/twist (°); column signs are sweep directions; declared bend endpoints, default side/twist; not clip |
| limits.png (`limitSheet`) | Skeleton axes orange X/teal Y/ink Z, hinge min/max arcs+teal stub/swing cones, [constraints](skeleton.md#constraints)/bendLimits |

Axial `spine.png` and [trunk frames](trunk-frames.md). Default four largest-volume-change joints; --top ≤12; --joints selects exact names.

## Coordinates and IDs

`rig.json` all joints; rest ungrounded / groundedRest after lift, recipe units; +X left/+Y up/+Z forward. Edit by name, not temporary ID.
