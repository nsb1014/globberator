# Tips and hinged pieces

## Give a limb a tip

`limbs[].tip`: null removes; custom (origin last joint, Y up/Z forward):
```json
{"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.035,0.025,0.06]}]}}
```
Stock sized to end: cap, hoof, foot, pad, claw, bird_foot, paw_digitigrade (toe-walking; size, dewclaw). `describe --part prims`; branched digits [joint trees](skeleton.md).
tip.forward default [0,0,1] aligns Z; tip.up [0,1,0] approximates Y. Shapes/hinges/contacts/params.offset turn together; params.pitch/yaw/roll inside frame. Left authored, right mirrors.

## Move a piece on a hinge

params.hinges; bind shape with hinge:NAME. Grip opens 35°:
```json
{"part":"prims","params":{"hinges":{"grip":{"pivot":[0,0.03,0.02],"axis":[1,0,0],"angle":35,"role":"grip"}},"shapes":[{"type":"cone","a":[0,0,0],"b":[0,0.1,-0.02],"r":[0.03,0.01]},{"type":"cone","hinge":"grip","a":[0,0.03,0.02],"b":[0,0.1,0.03],"r":[0.015,0.008]}]}}
```
role: jaw/grip/digit/fin/gill/spine/lure/eye. rig resolve gives actual hinge; tracks/ops within declared range, no auto clip. params.cap:"mouth" only explicit hand_to_mouth; params.joint:true adds unchained joint.

## Choose where a foot touches

tip.contactMode: omitted samples leg end; tipMesh lowest 15% visible tip clay (fails <3 vertices); anatomical requires params.contacts heel/sole/toe, turn/mirror with shapes. Plant points ≠ whole-foot clearance.
