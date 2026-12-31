# Design and refine locomotion

Author trajectory/timing/body transfer with [tracks and ops](motion-controls.md) or exact foot paths. [Support schedule](gaits.md) is an optional generic generator. Flight/swim: `ground:false`.

## Draw foot paths and let the rig solve the angles

Axial direct-rest clip: body keys + one [`hold`](holds.md) per foot (`"to":"scene"`, `at` path). Holds solve angles within declared ranges after body moves.

1. `describe --motion RECIPE`: actual joints, contacts, ranges. Author travel, support timing and swing height.
2. [`rootMotion`](motion-controls.md#travel-along-an-authored-path) travel; body carriers use sparse local rotation/translation, `"interpolation":"continuous"` through keys and weight transfer. Fore-aft hinge can't compensate sideways shift; frame swing cone/twist and carrier translation ranges within anatomy.
3. Hold `at` rows `[seconds,x,y,z]`: touchdown, **same position at liftoff**, lifted pass, next touchdown. Equal positions keep plant; intermediate points draw swing. `plant`/`release` verify timing, hold steers.
4. `scene` hold = **grounded recipe units** (X side, Y up/0 floor, Z forward). `point` = measured `limbs.contacts.sole` (absolute grounded rest, not offset); draw its `at` path. `turn:true` retains initial scene-relative direction; pose facing first or [helper joint](holds.md#steer-position-and-facing-with-a-helper-joint) to animate it. Omit turn for limb-facing. Without `point`, steer terminal origin (usually above sole, not Y=0). Finite [scene object](motion-environment.md#hold-directly-onto-an-object) `scene:NAME`: face/point metres, leg defaults sole and sole alignment without `turn` or custom `point`; `turn:"sole"` aligns custom grip, true/false authored facing.
5. Explicit root travel: goals already include displacement; don't subtract travel from plant. Straight traveling loop last full-cycle goal = first + lap travel; local body tracks close. Seam stance constant on each side in its respective lap's scene coordinates.

### An upright two-legged body

Illustrative fragments, not a complete clip: a 1.4-second cycle, 0.42 units
of travel, with the foot origin 0.04 units above its sole.

```json
{"rootMotion":[[0,0,0,0,0],[1.4,0,0,0.42,0]],
 "tracks":{"bone:pelvis.translation":{"interpolation":"continuous",
   "keys":[[0,0,-0.03,0],[0.17,0.021,-0.045,0],[0.43,0.03,-0.02,0],
           [0.7,0,-0.03,0],[0.87,-0.021,-0.045,0],[1.13,-0.03,-0.02,0],
           [1.4,0,-0.03,0]]}}}
```

```json
{"id":"leftFoot","op":"hold","limb":"leg_L","to":"scene","turn":true,"end":1.4,
 "at":[[0,0.094,0.04,0.063],[0.868,0.094,0.04,0.063],
       [1.0,0.094,0.116,0.163],[1.2,0.094,0.111,0.393],
       [1.4,0.094,0.04,0.483]]}
```

Left planted z=.063 until .868s, lifts and lands +.42. Right: previous touchdown through .168s, lift, plant at .7s through end; end +.42. Both holds and matching plant/release; declare sideways hip/body motion.

### A long, low four-legged body

Measure the different terminal heights, spread and ranges. For a forefoot
origin 0.055 units above its sole, down at 0.2 s and up at 0.9 s, these
interior path rows hold it still:
```json
[[0.2,0.11,0.055,0.31],[0.9,0.11,0.055,0.31]]
```

Individual remaining paths + pelvis/chest load transfer; same solver, no prescribed support order.

Miss: `try --clip ACTION --paths LIMB[,LIMB]`; inspect grip, limits, height/reach. `turn` facing may be unreachable even if position is reached. Export `holds`/`missedHolds`, slide/sink, limits and whole-mesh floor; watch skin/load transfer at normal speed.

## Coordinate a walk to the body

Schedule invokes contact solver; ≥3 supports coordinates transfer. `motion.massCenter`: recipe-space COM. Plan reports support intervals, requested/attainable travel/feasibility. Unreachable plant: check actual axis/range/reach, don't widen arbitrarily.

```sh
globberator motion plan RECIPE --clips ACTION
globberator try RECIPE --clip ACTION --views side,front --paths leg,body
globberator motion balance RECIPE --clip ACTION --out balance.json
```

`wholeBodyCorrection` and `gates.behavior.clips.ACTION.ground.support` in report are observations, not pose targets. Inspect actual load transfer at normal speed.

## Secondary motion

Explicit `dynamics` or [swing](swing.md) can add follow-through; none is
inherited from a clip name.

## Review a stride or stroke

[Motion audit](motion-audit.md) on export; compare local closure, travel, load transfer and skin at normal speed.
