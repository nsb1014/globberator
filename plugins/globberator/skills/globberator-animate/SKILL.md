---
name: globberator-animate
description: Use when authoring or changing walks, flight, swimming, gestures, grips, footfall timing or secondary movement.
---

# Animate

These are optional routes for authoring and viewing motion. The author determines the choreography and order.

1. **Read the rig.** `globberator describe --motion RECIPE` gives joint limits, limb chains and contact locations. A symmetric range of ±100° accepts bends in either direction.
2. **Travel, tracks and contacts.** `globberator describe --field motion.clips.rootMotion`, `globberator describe --field motion.clips.ops.hold` and `globberator describe --field motion.clips.ops.plant` explain the exact forms. Root motion specifies scene travel; tracks specify timed poses. Holds steer points within joint authority; plant/release verifies the baked contact rather than moving the foot.
3. **Look and adjust.** `globberator try RECIPE --clip NAME --views side,front,top --paths LIMB` shows the authored paths. The views expose relative body and limb motion, support timing and the loop seam.
4. **Review actual support and travel.** `globberator build RECIPE --clips NAME --out DIR` makes the export. `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` gives measured support, crossing and hinge evidence.
5. **Watch at normal speed.** `globberator video --glb FILE.glb --clips NAME --view three_quarter --seconds 4 --out FILE.mp4` records at real speed; the seconds option controls recording duration, including repeated cycles of a loop. Views reveal movement that a still image cannot.

**Clip syntax**

This value contains one local track, one hold with two timed world points, one plant and release, and a rootMotion track. Names and coordinates refer to a particular test rig; they do not generate a gait. The held point is the terminal origin, not the sole.

```json
{"from":"rest","length":0.5,"ground":true,"loop":false,"rootMotion":[[0,0,0,0,0],[0.5,0,0,0,0]],"tracks":{"bone:pelvis.translation":[[0,0,-0.026,0],[0.5,0,-0.026,0]]},"ops":[{"id":"h","op":"hold","limb":"hind_L","to":"scene","end":0.5,"at":[[0,0.343,0.0325,-0.1225],[0.5,0.343,0.0325,-0.1225]]},{"id":"p","op":"plant","limb":"hind_L","at":0},{"id":"r","op":"release","limb":"hind_L","at":0.5}]}
```

**Result distinctions**
- Reached holds do not determine body motion, ground contact or mesh clearance.
- A terminal target at y=0 positions its origin, not its sole. `motion.holdOutOfReach` reports a missed goal.
