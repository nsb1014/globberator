# Design and refine locomotion

[Tracks/ops](motion-controls.md) or [support schedule](gaits.md); flight/swim ground:false.

## Draw foot paths and let the rig solve the angles

Axial direct-rest body tracks + one hold/foot, to:scene; solves angles after body within limits. `describe --motion RECIPE` joints/contacts/ranges. [rootMotion](motion-controls.md#travel-along-an-authored-path), continuous body tracks; fore-aft hinges cannot compensate sideways shift (framed swing/twist and carrier translation ranges).
at [seconds,x,y,z] touchdown/same at liftoff/lifted pass/next touchdown; equal rows plant, plant/release verify. scene grounded recipe units X sideways Y up (0 floor) Z forward; point=limbs.contacts.sole absolute grounded rest, not offset. No point steers terminal origin above sole. turn:true preserves first facing, helper joint steers rotation, omitted follows limb. Finite [scene:NAME](motion-environment.md#hold-directly-onto-an-object) face/local point metres, default sole/alignment only absent turn/point, turn:sole aligns custom grip, true/false authored facing.
Goals include root displacement; straight traveling loop last=first+lap, local tracks close; seam stance constant per lap scene frame.

### An upright two-legged body

Fragments, 1.4s travel .42, foot origin .04 above sole.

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

Same solver no prescribed order; .055-origin forefoot planted .2–.9s: `[[0.2,0.11,0.055,0.31],[0.9,0.11,0.055,0.31]]`. Separate holds each foot. Turn facing may fail while position reaches; [holds](holds.md) measured holds/missedHolds.

## Coordinate a walk to the body

Scheduler ≥3 supports coordinated transfer; motion.massCenter recipe-space COM, motion plan support intervals/requested vs attainable travel/feasibility. Report wholeBodyCorrection and gates.behavior.clips.ACTION.ground.support observations not targets.

## Secondary motion

Explicit dynamics/[swing](swing.md); no name-derived springs.

## Review a stride or stroke

[Motion audit](motion-audit.md) export; [motion balance](balance.md) estimated loads.
