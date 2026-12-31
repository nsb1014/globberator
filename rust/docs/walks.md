# Design and refine locomotion

[Tracks and ops](motion-controls.md) or [support schedules](gaits.md). For flight or swimming, set `ground:false`.

## Draw foot paths and let the rig solve the angles

An axial direct-rest clip can key body motion and use one hold per foot with `to:scene`. The hold solves angles within limits after body motion. `describe --motion RECIPE` lists joints, contacts and ranges. See [rootMotion](motion-controls.md#travel-along-an-authored-path) and continuous body tracks. A fore-aft hinge cannot compensate sideways shift; this requires suitable framed swing and twist ranges and carrier translation limits.

`at` rows are [seconds,x,y,z] for touchdown, the same point at liftoff, a lifted passing point and the next touchdown. Equal positions keep a plant; plant/release verify it.

Scene targets use grounded recipe units, X sideways, Y up (0 floor), Z forward. `point` is the absolute grounded rest position of `limbs.contacts.sole`, not an offset. Without point, the hold steers the terminal origin, usually above the sole. `turn:true` preserves first facing; a helper joint steers rotation. Without turn, facing follows the limb. A finite [scene:NAME](motion-environment.md#hold-directly-onto-an-object) uses face and local point in metres. A leg uses sole grip and alignment by default only if both turn and point are absent. `turn:sole` aligns a custom grip; explicit true or false keeps authored facing.

Hold goals already include root displacement. In a straight traveling loop the last goal equals first plus lap travel, with local tracks closing. A seam stance stays constant in each lap's scene frame.

### An upright two-legged body

Fragments for a 1.4-second cycle traveling 0.42 units, with a foot origin 0.04 units above the sole:

```json
"rootMotion":[[0,0,0,0,0],[1.4,0,0,0.42,0]],
"tracks":{"bone:pelvis.translation":{"interpolation":"continuous",
 "keys":[[0,0,-0.03,0],[0.17,0.021,-0.045,0],[0.7,0,-0.03,0],[0.87,-0.021,-0.045,0],[1.4,0,-0.03,0]]}}
```
```json
{"id":"leftFoot","op":"hold","limb":"leg_L","to":"scene","turn":true,"end":1.4,
 "at":[[0,0.094,0.04,0.063],[0.868,0.094,0.04,0.063],[1.0,0.094,0.116,0.163],[1.4,0.094,0.04,0.483]]}
```

### A long, low four-legged body

The solver uses no prescribed order. For a forefoot origin 0.055 units above its sole, planted between 0.2 and 0.9 seconds: `[[0.2,0.11,0.055,0.31],[0.9,0.11,0.055,0.31]]`. Use separate holds for each foot. A facing goal may fail even when position is reached; [holds](holds.md) reports measured holds and missedHolds.

## Coordinate a walk to the body

The scheduler coordinates transfer for three or more supports. `motion.massCenter` is the centre of mass in recipe units. `motion plan` reports support intervals, requested and attainable travel, and feasibility. `wholeBodyCorrection` and `gates.behavior.clips.ACTION.ground.support` are measured results, not targets.

## Secondary motion

Explicit `dynamics` or [swing](swing.md) adds secondary movement. Clip names do not create springs.

## Review a stride or stroke

[Motion audit](motion-audit.md) measures the export. [Motion balance](balance.md) estimates loads.
