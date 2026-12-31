# Move many bones with one value

Named 0–1 `motion.drivers`; key values in clips. Example mirrored three-segment wing with jointed quills:

```json
"motion":{"drivers":{"fold":{"pair":true,"moves":{
  "pose:wing":[{"aim":[0.15,-0.05,-1],"face":[1,0.35,0],"to":0.8},
              {"aim":[0.1,0.12,1],"face":[1,0.35,0],"from":0.1,"to":0.9},
              {"aim":[0,0,-1],"face":[1,0.35,0],"from":0.2}],
  "row:quill.rotation":{"first":[[0,0,0,0],[1,0,-45,0]],"last":[[0,0,0,0],[1,0,0,0]]}
}}},"clips":{"stretch":{"from":"rest","ground":false,"length":2,"loop":true,
  "tracks":{"driver:fold":[[0,1],[1,0],[2,1]]}}}}
```

Declare [constraints](skeleton.md#constraints) covering aims (swing/twist or framed free); exact resolved row-piece names, mirrored Y angles opposite.

## Moves

- `pose:LIMB`: fixed length; `aim` direction, `face` top/front if upright; carrier-frame [out,up,forward], out away from body on both sides. `null` skips segment, later aims retained. `from`/`to`: driver-value turn interval, stagger shoulder/wrist.
- `bone:NAME.rotation`/`.translation`/`.slide`/[`.glide`](glides.md): [tracks](motion-controls.md) keyed by value.
- `row:UID.rotation`: jointed (`"joint":true`) [row](rows.md), interpolate first/last keys across pieces; stagger by key values.
- `shape:NAME`: [shape](shapes.md) e.g. `[[0,0],[1,1]]`.

## Pairs

`"pair":true`: unsuffixed left moves mirror right. `driver:fold` both; `driver:fold_L`/`driver:fold_R` single.

## How it combines

0 reveals clip/springs; bone/row moves start at 0; shape may start on. 1 replaces pose, adds other moves. Value eases; moves proportional; drivers after tracks, before ops/springs/holds. Direct-rest has no implicit wing action; scheduled quiet wing: `articulation.poses:{"stand":"rest","move":"rest","air":"rest"}`. Report min/max.

Neither solves joint limits nor avoids collisions.
