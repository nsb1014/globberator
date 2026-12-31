# Inspect the rig before editing

`globberator rig inspect RECIPE --out DIR [--joints BONE,...] [--top 4] [--map-only]`

## Quick map for declaring motion

`--map-only` draws assembled rest clay from front, side and top, with up to 24 selected joints per page. It skips sweeps and weights. Orange means undeclared rotation, plum unresolved, ink fixed or zero, and teal a declared range. Translation (default zero), scale (unit), slide and glide are separate. No range is inferred or applied.
`joint-map.json` records exact names, parents, owners, rest positions, limits and sources, plus omitted labels per view. It uses the same revision as `rig resolve`. IDs depend on topology; use names for [constraints](skeleton.md#constraints).

## Full inspection

| File (report key) | Contents |
|---|---|
| skeleton.png (`contactSheet`) | One-based head IDs, parent lines, orange selection; Leader lines and other views identify overlapping joints. Dense labels may be omitted; index includes root. |
| clay.png (`claySheet`) | Unlabelled same mesh; Both sheets use orthographic views at the same scale: front +X right, +Y up; side -Z right, +Y up; top +X right, -Z up |
| weights.png (`weightSheet`) | One row per selected bone in selection order; own weights, not descendants. Blue 0, green 0.5, red 1. Side camera faces selected side. |
| articulation.png (`articulationSheet`) | One fixed close-up per row: rest, then positive and negative bend, side bend and twist (degrees). Column signs are sweep directions. Declared bend endpoints and default side/twist probes, not clip poses. |
| limits.png (`limitSheet`) | Skeleton axes: orange X, teal Y, ink Z. Hinge minimum and maximum arcs, teal axis stub, and swing cones from [constraints](skeleton.md#constraints) or `bendLimits`. |

Axial bodies also get `spine.png` and [trunk frames](trunk-frames.md). The default selection is the four joints with largest volume changes. `--top` accepts up to 12; `--joints` selects exact names.

## Coordinates and IDs

`rig.json` lists all joints. `rest` is ungrounded; `groundedRest` includes floor lift. Both use recipe units: +X left, +Y up, +Z forward. Edit by name, not temporary ID.
