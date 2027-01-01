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

**One hand-authored walk**

This complete clip value is tested on a specific four-leg rig with adequate joint ranges. The hips turn and roll with the hind legs, the chest counter-turns and rolls, and the body dips twice per cycle. Constant world goals are stance; lifted rows are swing. The paths steer this rig's terminal origins, not sole heights. Its measured plants verify and the holds reach; the coordinates and timing are not a universal gait.

```json
{"from":"rest","ground":true,"length":1.16,"loop":true,"rootMotion":[[0,0,0,0,0],[1.16,0,0,0.34,0]],"tracks":{"bone:pelvis.translation":{"interpolation":"continuous","keys":[[0,-0.01,-0.026,0],[0.145,-0.007,-0.014,0],[0.29,0.0,-0.026,0],[0.435,0.007,-0.014,0],[0.58,0.01,-0.026,0],[0.725,0.007,-0.014,0],[0.87,0.0,-0.026,0],[1.015,-0.007,-0.014,0],[1.16,-0.01,-0.026,0]]},"bone:pelvis.rotation":{"interpolation":"continuous","keys":[[0,0,-3.0,-2.121],[0.29,0,0.0,2.121],[0.58,0,3.0,2.121],[0.87,0,0.0,-2.121],[1.16,0,-3.0,-2.121]]},"bone:chest.rotation":{"interpolation":"continuous","keys":[[0,0,3.0,0.0],[0.29,0,-3.0,-4.243],[0.58,0,-3.0,0.0],[0.87,0,3.0,4.243],[1.16,0,3.0,0.0]]}},
"ops":[
{"id":"hind_L","op":"hold","limb":"hind_L","to":"scene","turn":true,"end":1.16,"at":[[0,0.343,0.0325,-0.1225],[0.87,0.343,0.0325,-0.1225],[1.015,0.343,0.0975,0.0475],[1.16,0.343,0.0325,0.2175]]},
{"id":"fore_L","op":"hold","limb":"fore_L","to":"scene","turn":true,"end":1.16,"at":[[0,0.343,0.0325,0.1225],[0.145,0.343,0.0975,0.2925],[0.29,0.343,0.0325,0.4625],[1.16,0.343,0.0325,0.4625]]},
{"id":"hind_R","op":"hold","limb":"hind_R","to":"scene","turn":true,"end":1.16,"at":[[0,-0.343,0.0325,-0.2925],[0.29,-0.343,0.0325,-0.2925],[0.435,-0.343,0.0975,-0.1225],[0.58,-0.343,0.0325,0.0475],[1.16,-0.343,0.0325,0.0475]]},
{"id":"fore_R","op":"hold","limb":"fore_R","to":"scene","turn":true,"end":1.16,"at":[[0,-0.343,0.0325,0.2925],[0.58,-0.343,0.0325,0.2925],[0.725,-0.343,0.0975,0.4625],[0.87,-0.343,0.0325,0.6325],[1.16,-0.343,0.0325,0.6325]]},
{"id":"hind_L_down","op":"plant","limb":"hind_L","at":0},
{"id":"hind_L_up","op":"release","limb":"hind_L","at":0.87},
{"id":"fore_L_down","op":"plant","limb":"fore_L","at":0.29},
{"id":"fore_L_up","op":"release","limb":"fore_L","at":1.16},
{"id":"hind_R_down","op":"plant","limb":"hind_R","at":0.58},
{"id":"hind_R_up","op":"release","limb":"hind_R","at":0.29},
{"id":"fore_R_down","op":"plant","limb":"fore_R","at":0.87},
{"id":"fore_R_up","op":"release","limb":"fore_R","at":0.58}
]}
```

**Mistakes to avoid**
- Reached foot targets do not specify body motion: holds can succeed even when the body has no turning, rolling or dipping tracks.
- A terminal target at y=0 positions the terminal origin, not its sole. A reached hold is not a guarantee of ground contact or mesh clearance.
- Body pose changes the reach required by the holds: on this example rig a 5° turn missed the front goals by about 25 mm, while 3° reached them. `motion.holdOutOfReach` reports a missed goal, not a prescribed pose change.
