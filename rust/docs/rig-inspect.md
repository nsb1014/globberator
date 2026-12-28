# Inspect the rig before editing

Run `globberator rig inspect RECIPE --out DIR [--joints BONE,...] [--top 4] [--map-only]`.
Use the numbered skeleton to find a joint, then use its name in `--joints`
or an edit. For example, inspect both elbows of a four-legged recipe.

```sh
globberator rig inspect RECIPE.json --out out/elbows \
  --joints fore_lower_L,fore_lower_R
```

## Quick map for declaring motion

`globberator rig inspect RECIPE --out DIR --map-only` draws the assembled rig
without the articulation sweep or weight renders. The numbered pages show
up to 24 selected joints each against the full rest clay, from front, side
and top. Use `--joints NAME,...` to focus on an area once you know the names.

Orange means no rotation range was declared, plum means a declaration could
not be resolved, dark ink means explicitly fixed or declared zero rotation,
and teal means a declared rotation range. Translation, scale and specialized
slide/glide allowances are separate; see each row in `joint-map.json`.
Omitted translation and scale mean undeclared zero translation and unit scale.
The map does not infer or apply any motion range.

Read `joint-map.json` for the exact assembled name, parent, owner, rest
position, resolved limit and declaration source. It includes the same recipe
revision as `rig resolve` and lists any omitted labels per view. Use the names,
not the temporary numbers, in [grouped constraints](skeleton.md#constraints)
or individual joint declarations. Re-run the map after editing the recipe;
a number may identify a different bone after a topology change.

## Full inspection

* **skeleton.png** (`contactSheet`) labels bone heads by one-based ID. Lines
  connect each head to its parent. Orange labels mark the selection. For
  overlapping joints follow the leaders or check another view. Very dense
  projections can omit labels when the sheet fills. The index lists every
  bone, including the ground root.
* **clay.png** (`claySheet`) shows the same rest mesh with labels hidden.
  Both sheets use front, side and top orthographic views at one scale.
  In front, +X points right and +Y points up. In side, -Z points right and
  +Y up. In top, +X points right and -Z up.
* **weights.png** (`weightSheet`) shows the selected bones in order,
  one per row. Dark blue is zero weight, green is half and red is full
  weight. The side camera faces the selected side of the animal. Each
  row shows that bone's own influence and excludes descendant weights.
* **articulation.png** (`articulationSheet`) holds a fixed close-up for
  each row, starting with rest, followed by positive and negative bend,
  side and twist probes. The column signs name the sweep directions.
  Each angle in degrees is relative to rest. A limited joint uses its
  bend endpoints. Side and twist use default probes. These are test poses.
  Check the actual clip before changing anatomy.
* **limits.png** (`limitSheet`) is a skeleton-only draft in the same three
  views. It draws authored joint axes (orange x, teal y, ink z), hinge arcs
  from `min` to `max` with the hinge axis as a teal stub, and swing cones.
  They come from a joint's [`constraint`](skeleton.md#constraints) or a limb's `bendLimits`.

An axial body also reports `spine.png` and trunk frames (see [trunk frames](trunk-frames.md)).

The full inspection without `--joints` selects the four joints with largest volume changes; `--top` selects up to 12.

## Coordinates and IDs

`rig.json` lists every joint. `rest` is its place in recipe units, as you write it, and
`groundedRest` is the same with the feet on the ground. +X is the animal's left, +Y up and +Z
forward. The numbers on the sheet change when bones are added, so use names in edits.
