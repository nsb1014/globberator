# Inspect the rig before editing

Run `globberator rig inspect RECIPE --out DIR [--joints BONE,...] [--top 4] [--map-only]`.
Use exact names from the numbered map in `--joints` or edits.

```sh
globberator rig inspect RECIPE.json --out out/elbows \
  --joints fore_lower_L,fore_lower_R
```

## Quick map for declaring motion

`--map-only`: assembled rig, no sweep/weights; front/side/top rest clay, up to 24 selected joints/page. `--joints NAME,...` focuses selection.

Orange: undeclared rotation; plum: unresolved; dark ink: fixed/zero; teal: declared range. Translation, scale, slide/glide separate in `joint-map.json`; omitted = zero translation/unit scale. No inferred/applied ranges.

`joint-map.json`: exact assembled name, parent, owner, rest position, resolved limit/source, omitted labels/view, same revision as `rig resolve`. IDs change with topology; names for [grouped/individual constraints](skeleton.md#constraints).

## Full inspection

* **skeleton.png** (`contactSheet`): one-based head IDs, parent lines, orange selection. Follow leaders/other views for overlapping joints; dense sheets omit labels. Index includes all bones/root.
* **clay.png** (`claySheet`): same rest mesh without labels. Both sheets orthographic, one scale: front +X right/+Y up; side -Z right/+Y up; top +X right/-Z up.
* **weights.png** (`weightSheet`): selected bones in order, one/row; blue 0, green 0.5, red 1. Side camera faces selected side; own weights, not descendants.
* **articulation.png** (`articulationSheet`): fixed close-up/row, rest then ±bend/side/twist probes (degrees from rest). Limited joints use bend endpoints, side/twist default probes; not actual clip poses.
* **limits.png** (`limitSheet`): skeleton-only same views, authored axes (orange X, teal Y, ink Z), min/max hinge arcs/teal axis stub, swing cones from [constraints](skeleton.md#constraints)/`bendLimits`.

An axial body also reports `spine.png` and trunk frames (see [trunk frames](trunk-frames.md)).

The full inspection without `--joints` selects the four joints with largest volume changes; `--top` selects up to 12.

## Coordinates and IDs

`rig.json`: all joints; `rest` recipe units, `groundedRest` after floor lift. +X creature left, +Y up, +Z forward. IDs temporary; edit by name.
