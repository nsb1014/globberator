# Move many bones with one value

A driver is a named value from 0 to 1. One value can fold a wing, raise a crest, close a
hand or curl a tail. Clips animate the value, so a shape is worked out once and
reused in every clip.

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

This fragment assumes a mirrored three-segment limb named `wing`, jointed
paired row `quill`, and jointed row `crest`. Declare the intended ranges of
every driven joint first (see [constraints](skeleton.md#constraints)). Use
resolved exact joint names for the row pieces; the mirrored Y rotation has
opposite signs on the two sides. The limb needs swing/twist or explicitly
framed free constraints that cover the authored directions. A driver does
not authorize motion merely by naming a joint.

## Moves

- **`pose:LIMB`** turns each segment of a limb to a direction and never changes its
  length. `aim` is where the segment points and `face` is where its top ends up (its
  front, for a segment that stands upright at rest). Both are `[out, up, forward]`
  against the bone that carries the limb. `out` is away from the body on either side. Use
  `null` to leave a segment alone. The segments after it still find their aims while it moves.
- **`from` and `to`** are the driver values at which a segment starts and ends its turn. Stagger
  them so the shoulder leads and the wrist follows.
- **`bone:NAME.rotation`**, `.translation`, `.slide` and [`.glide`](glides.md) are the usual
  [bone tracks](motion-controls.md), with the driver's value in place of the time.
- **`row:UID.rotation`** moves every piece of a [row](rows.md). Give the first piece's and the
  last piece's keys, and the others fall evenly between. Key the ends at different values
  to make one end lead. The pieces need `"joint": true`.
- **`shape:NAME`** turns on a [shape](shapes.md) of the skin: `[[0, 0], [1, 1]]`.

## Pairs

With `"pair": true`, write each move for the left side and leave out `_L`. The right side
is mirrored. `driver:fold` moves both sides, and `driver:fold_L` or `driver:fold_R` moves one.

## How it combines

- At 0 a driver changes nothing, so the clip shows through and springs keep their bones.
  Every `bone:` and `row:` move has to start from 0. A `shape:` move may start on, so that
  one shape gives way to another. At 1 a pose replaces what the
  limb was doing, and other moves add to it.
- Drivers run after the clip's own tracks and before typed ops, springs and holds.
- The value eases between its keys. Moves follow the value in proportion.
- A direct clip from rest has no automatic wing motion. When using an explicitly
  requested procedural support route that folds a wing, set its
  `articulation.poses` to `{"stand": "rest", "move": "rest", "air": "rest"}`
  if the driver should handle folding.
- The report lists each clip's drivers with their lowest and highest values.

The driver pose is not a limit-constrained solve and does not keep a limb out
of the body. The baked result still has to respect the declared joint intent. Give one clip the
driver's whole range and run `check`, which reports clipping, stretched skin and anything
below the floor along the way. A long limb often dips halfway through. Add a move that lifts it
there and is zero at both ends:

```json
"bone:wing_humerus.rotation": [[0, 0, 0, 0], [0.5, 0, 0, 28], [1, 0, 0, 0]]
```
