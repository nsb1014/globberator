# Move many bones with one value

Named `motion.drivers` have values from 0 to 1; key them in clips. Example: mirrored three-segment wing with jointed quills.

```json
"motion":{"drivers":{"fold":{"pair":true,"moves":{
  "pose:wing":[{"aim":[0.15,-0.05,-1],"face":[1,0.35,0],"to":0.8},
              {"aim":[0.1,0.12,1],"face":[1,0.35,0],"from":0.1,"to":0.9},
              {"aim":[0,0,-1],"face":[1,0.35,0],"from":0.2}],
  "row:quill.rotation":{"first":[[0,0,0,0],[1,0,-45,0]],"last":[[0,0,0,0],[1,0,0,0]]}
}}},"clips":{"stretch":{"from":"rest","ground":false,"length":2,"loop":true,
  "tracks":{"driver:fold":[[0,1],[1,0],[2,1]]}}}}
```

Declare [constraints](skeleton.md#constraints) that cover the aims (swing/twist or framed free). Use exact resolved row-piece names. Mirrored Y angles have opposite signs.

## Moves

- `pose:LIMB` keeps segment lengths fixed. `aim` sets direction and `face` sets the top (front if upright). Coordinates are [out,up,forward] in the carrier frame, with out away from the body on both sides. A null skips a segment but later aims still apply. `from` and `to` define the driver-value interval for a segment's turn.
- `bone:NAME.rotation`, `.translation`, `.slide` and [`.glide`](glides.md) are [tracks](motion-controls.md) keyed by driver value.
- `row:UID.rotation` interpolates first and last keys across a jointed [row](rows.md) (`"joint":true`). Different key values stagger pieces.
- `shape:NAME` drives a [shape](shapes.md), for example `[[0,0],[1,1]]`.

## Pairs

With `"pair":true`, unsuffixed left moves mirror on the right. `driver:fold` drives both; `driver:fold_L` and `driver:fold_R` drive one side.

## How it combines

At 0, the underlying clip and springs show. Bone and row moves must start at 0; shapes may start on. At 1, a pose replaces the limb's motion while other moves add to it. Driver values ease and moves follow them proportionally. Drivers run after tracks and before ops, springs and holds.

Direct-rest clips have no implicit wing action. To keep a scheduled wing quiet, set `articulation.poses:{"stand":"rest","move":"rest","air":"rest"}`. The report gives minimum and maximum driver values.

Drivers neither solve joint limits nor avoid collisions.
