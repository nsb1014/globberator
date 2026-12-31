# Tips and hinged pieces

## Give a limb a tip

`limbs[].tip`: null removes the tip. Custom tips use the last joint as origin, with Y up and Z forward.
```json
{"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.035,0.025,0.06]}]}}
```
Stock tips are sized to the limb end: cap, hoof, foot, pad, claw, bird_foot and paw_digitigrade (toe-walking, with `size` and `dewclaw`). See `describe --part prims` and [joint trees](skeleton.md) for branched digits.
`tip.forward` (default [0,0,1]) aligns Z. `tip.up` (default [0,1,0]) approximates Y. Shapes, hinges, contacts and `params.offset` turn together. `params.pitch`, `yaw` and `roll` act inside the turned frame. Author the left side; the right mirrors it.

## Move a piece on a hinge

`params.hinges` defines moving pieces. Bind a shape with `hinge:NAME`. This grip opens 35 degrees:
```json
{"part":"prims","params":{"hinges":{"grip":{"pivot":[0,0.03,0.02],"axis":[1,0,0],"angle":35,"role":"grip"}},"shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.1,-0.02],"r":[0.03,0.01]},{"type":"cone","hinge":"grip","a":[0,0.03,0.02],"b":[0,0.1,0.03],"r":[0.015,0.008]}]}}
```
`role` accepts jaw, grip, digit, fin, gill, spine, lure or eye. `rig resolve` gives the actual hinge; use tracks or ops within the declared range. No clip is created automatically. `params.cap:"mouth"` is only for explicit `hand_to_mouth`; `params.joint:true` adds a joint to an unchained part.

## Choose where a foot touches

`tip.contactMode` omitted samples the leg end. `tipMesh` samples the lowest 15% of visible tip clay and fails with fewer than three vertices. `anatomical` requires `params.contacts` heel, sole and toe, which turn and mirror with the shapes. Plant points do not establish whole-foot clearance.
