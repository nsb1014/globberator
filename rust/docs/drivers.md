# Move many bones with one value

Named 0–1 drivers coordinate reusable moves (wing fold, grasp, crest raise). Key their values in clips.

```json
"motion": {
  "drivers": {
    "fold": {"pair": true, "moves": {
      "pose:wing": [
        {"aim": [0.15, -0.05, -1], "face": [1, 0.35, 0], "to": 0.8},
        {"aim": [0.1, 0.12, 1], "face": [1, 0.35, 0], "from": 0.1, "to": 0.9},
        {"aim": [0, 0, -1], "face": [1, 0.35, 0], "from": 0.2}],
      "row:quill.rotation": {"first": [[0, 0, 0, 0], [1, 0, -45, 0]], "last": [[0, 0, 0, 0], [1, 0, 0, 0]]}}},
    "raise": {"moves": {"row:crest.rotation": {"first": [[0, 0, 0, 0], [1, 40, 0, 0]], "last": [[0, 0, 0, 0], [1, 70, 0, 0]]}}}
  },
  "clips": {
    "stretch": {"from": "rest", "ground": false, "length": 2, "loop": true, "tracks": {"driver:fold": [[0, 1], [1, 0], [2, 1]]}},
    "partial_fold": {"from": "rest", "ground": false, "length": 1, "loop": true, "tracks": {"driver:fold": [[0, 0.3], [0.2, 0], [0.7, 0], [1, 0.3]], "driver:raise": [[0, 0], [0.5, 1], [1, 0]]}}
  }
}
```

Example: mirrored three-segment `wing`, jointed paired row `quill`, jointed row `crest`. Declare [constraints](skeleton.md#constraints) for every driven joint; use exact resolved row-piece joint names (mirrored Y rotation has opposite signs). Limb needs swing/twist or framed free constraints covering the directions.

## Moves

- `pose:LIMB` turns each segment without changing length. `aim` = segment direction; `face` = top (front if upright at rest). Both `[out,up,forward]` in carrier bone frame; out means away from body on either side. `null` leaves a segment alone; later segments still find their aims.
- `from`/`to`: driver values starting/ending a segment's turn; stagger for shoulder-led/wrist-following motion.
- `bone:NAME.rotation`, `.translation`, `.slide`, [`.glide`](glides.md): [bone tracks](motion-controls.md) keyed by driver value, not time.
- `row:UID.rotation`: [row](rows.md) pieces interpolate evenly between first/last keys. Different key values stagger motion. Requires `"joint":true`.
- **`shape:NAME`** turns on a [shape](shapes.md) of the skin: `[[0, 0], [1, 1]]`.

## Pairs

`"pair":true`: author left moves without `_L`; right mirrors. `driver:fold` = both, `driver:fold_L`/`driver:fold_R` = one.

## How it combines

- At 0 the clip and springs show through; `bone:`/`row:` moves must start from 0. `shape:` may start on (crossfade). At 1 a pose replaces the limb's motion; other moves add.
- Drivers run after the clip's own tracks and before typed ops, springs and holds.
- The value eases between its keys. Moves follow the value in proportion.
- Direct-rest clips have no automatic wing motion. For a support route whose driver should fold the wing, set `articulation.poses` to `{"stand":"rest","move":"rest","air":"rest"}`.
- The report lists each clip's drivers with their lowest and highest values.

Driver poses neither solve limits nor avoid overlap. Baked motion must respect declared joint intent; inspect intermediate clipping/stretch/floor penetration. Lift a dipping limb without changing endpoints:

```json
"bone:wing_humerus.rotation": [[0, 0, 0, 0], [0.5, 0, 0, 28], [1, 0, 0, 0]]
```
